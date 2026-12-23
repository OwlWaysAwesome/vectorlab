use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use serde::Serialize;
use vectorlab_lib::{
    svg::{
        export::{export_vector_bytes, ExportFormat},
        validation::validate_svg,
    },
    vectorization::{
        vectorize, BackgroundMode, BackgroundSelection, Preset, ProcessingMode, StructureSelection,
        SymmetryMode, VectorizationOptions, VectorizationRequest,
    },
};

const SUPPORTED_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

#[derive(Debug, Clone)]
struct CliConfig {
    inputs: Vec<PathBuf>,
    output_file: Option<PathBuf>,
    out_dir: Option<PathBuf>,
    format: ExportFormat,
    recursive: bool,
    overwrite: bool,
    json: bool,
    quiet: bool,
    options: VectorizationOptions,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ConversionRecord {
    input: String,
    output: String,
    format: String,
    width: u32,
    height: u32,
    shapes: usize,
    nodes: usize,
    colors: usize,
    svg_bytes: usize,
    output_bytes: usize,
    raster_fidelity: f64,
    processing_time_ms: u128,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CliSummary {
    converted: usize,
    failed: usize,
    results: Vec<ConversionRecord>,
    errors: Vec<String>,
}

fn default_options() -> VectorizationOptions {
    VectorizationOptions {
        mode: ProcessingMode::Balanced,
        preset: Preset::Auto,
        color_precision: 7,
        filter_speckle: 4,
        path_precision: 2,
        corner_threshold: 60,
        length_threshold: 4.0,
        splice_threshold: 45,
        hierarchical: true,
        background: BackgroundSelection::default(),
        structure: StructureSelection::default(),
    }
}

fn usage() -> &'static str {
    "VectorLab CLI — local deterministic raster-to-vector converter

USAGE:
  vectorlab-cli <INPUT>... [-o <FILE> | --out-dir <DIR>] [OPTIONS]

ARGS:
  <INPUT>...                  One or more raster image files or directories
                              (PNG, JPEG, WebP, BMP)

OPTIONS:
  -o, --output <FILE>         Output file path (single input file only)
  -d, --out-dir <DIR>         Output directory for converted vector files
  -f, --format <FMT>          svg | pdf | eps | dxf [default: svg]
  -r, --recursive             Recurse into subdirectories when given folders
      --overwrite             Overwrite existing output files
      --mode <MODE>           fast | balanced | max-precision [default: balanced]
      --preset <PRESET>       auto | logo | illustration | line-art | detailed [default: auto]
      --background <BG>       auto | transparent | white | black | #RRGGBB [default: auto]
      --color-precision <N>   Color quantization precision 1..8 [default: 7]
      --corner-threshold <N>  Corner preservation degrees 0..180 [default: 60]
      --speckle <N>           Filter speckles up to N pixels [default: 4]
      --path-precision <N>    Decimal precision 0..6 [default: 2]
      --symmetry <MODE>       off | conservative | strong [default: conservative]
      --flat                  Use cutout layers instead of hierarchical stacking
      --json                  Print machine-readable JSON summary to stdout
  -q, --quiet                 Suppress per-file progress output
  -h, --help                  Show this help text
  -V, --version               Show version"
}

fn parse_mode(value: &str) -> Result<ProcessingMode, String> {
    match value.to_ascii_lowercase().as_str() {
        "fast" => Ok(ProcessingMode::Fast),
        "balanced" => Ok(ProcessingMode::Balanced),
        "max" | "max-precision" | "maxprecision" => Ok(ProcessingMode::MaxPrecision),
        other => Err(format!(
            "Invalid --mode '{other}' (expected fast, balanced, or max-precision)"
        )),
    }
}

fn parse_preset(value: &str) -> Result<Preset, String> {
    match value.to_ascii_lowercase().as_str() {
        "auto" => Ok(Preset::Auto),
        "logo" => Ok(Preset::Logo),
        "illustration" => Ok(Preset::Illustration),
        "line-art" | "lineart" => Ok(Preset::LineArt),
        "detailed" => Ok(Preset::Detailed),
        other => Err(format!(
            "Invalid --preset '{other}' (expected auto, logo, illustration, line-art, or detailed)"
        )),
    }
}

fn parse_background(value: &str) -> Result<BackgroundSelection, String> {
    match value.to_ascii_lowercase().as_str() {
        "auto" => Ok(BackgroundSelection {
            mode: BackgroundMode::Auto,
            color: None,
        }),
        "transparent" => Ok(BackgroundSelection {
            mode: BackgroundMode::Transparent,
            color: None,
        }),
        "white" => Ok(BackgroundSelection {
            mode: BackgroundMode::White,
            color: None,
        }),
        "black" => Ok(BackgroundSelection {
            mode: BackgroundMode::Black,
            color: None,
        }),
        hex if hex.starts_with('#')
            && hex.len() == 7
            && hex[1..].chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            Ok(BackgroundSelection {
                mode: BackgroundMode::Custom,
                color: Some(hex.to_string()),
            })
        }
        other => Err(format!(
            "Invalid --background '{other}' (expected auto, transparent, white, black, or #RRGGBB)"
        )),
    }
}

fn parse_symmetry(value: &str) -> Result<SymmetryMode, String> {
    match value.to_ascii_lowercase().as_str() {
        "off" => Ok(SymmetryMode::Off),
        "conservative" => Ok(SymmetryMode::Conservative),
        "strong" => Ok(SymmetryMode::Strong),
        other => Err(format!(
            "Invalid --symmetry '{other}' (expected off, conservative, or strong)"
        )),
    }
}

enum ParseOutcome {
    Help,
    Version,
    Run(CliConfig),
}

fn parse_args<I, S>(args: I) -> Result<ParseOutcome, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut iter = args.into_iter().map(Into::into);
    let mut config = CliConfig {
        inputs: Vec::new(),
        output_file: None,
        out_dir: None,
        format: ExportFormat::Svg,
        recursive: false,
        overwrite: false,
        json: false,
        quiet: false,
        options: default_options(),
    };

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(ParseOutcome::Help),
            "-V" | "--version" => return Ok(ParseOutcome::Version),
            "-o" | "--output" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --output".to_string())?;
                config.output_file = Some(PathBuf::from(value));
            }
            "-d" | "--out-dir" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --out-dir".to_string())?;
                config.out_dir = Some(PathBuf::from(value));
            }
            "-f" | "--format" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --format".to_string())?;
                config.format = ExportFormat::parse(&value)?;
            }
            "-r" | "--recursive" => config.recursive = true,
            "--overwrite" => config.overwrite = true,
            "--json" => config.json = true,
            "-q" | "--quiet" => config.quiet = true,
            "--flat" => config.options.hierarchical = false,
            "--mode" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --mode".to_string())?;
                config.options.mode = parse_mode(&value)?;
            }
            "--preset" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --preset".to_string())?;
                config.options.preset = parse_preset(&value)?;
            }
            "--background" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --background".to_string())?;
                config.options.background = parse_background(&value)?;
            }
            "--color-precision" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --color-precision".to_string())?;
                config.options.color_precision = value
                    .parse::<i32>()
                    .map_err(|_| format!("Invalid --color-precision '{value}'"))?
                    .clamp(1, 8);
            }
            "--corner-threshold" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --corner-threshold".to_string())?;
                config.options.corner_threshold = value
                    .parse::<i32>()
                    .map_err(|_| format!("Invalid --corner-threshold '{value}'"))?
                    .clamp(0, 180);
            }
            "--speckle" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --speckle".to_string())?;
                config.options.filter_speckle = value
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid --speckle '{value}'"))?;
            }
            "--path-precision" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --path-precision".to_string())?;
                config.options.path_precision = value
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --path-precision '{value}'"))?
                    .min(6);
            }
            "--symmetry" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --symmetry".to_string())?;
                config.options.structure.symmetry = parse_symmetry(&value)?;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown option '{flag}' (run with --help)"));
            }
            positional => config.inputs.push(PathBuf::from(positional)),
        }
    }

    if config.inputs.is_empty() {
        return Err("No input files or directories provided (run with --help)".into());
    }
    if config.output_file.is_some() && config.out_dir.is_some() {
        return Err("Specify either --output or --out-dir, not both".into());
    }
    Ok(ParseOutcome::Run(config))
}

fn is_supported_raster(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            SUPPORTED_EXTENSIONS
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
        .unwrap_or(false)
}

fn collect_inputs(
    inputs: &[PathBuf],
    recursive: bool,
) -> Result<Vec<(PathBuf, Option<PathBuf>)>, String> {
    let mut files = Vec::new();
    for input in inputs {
        if !input.exists() {
            return Err(format!("Input path does not exist: {}", input.display()));
        }
        if input.is_file() {
            files.push((input.clone(), None));
        } else if input.is_dir() {
            collect_dir(input, input, recursive, &mut files)?;
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn collect_dir(
    root: &Path,
    current: &Path,
    recursive: bool,
    out: &mut Vec<(PathBuf, Option<PathBuf>)>,
) -> Result<(), String> {
    let entries = fs::read_dir(current)
        .map_err(|error| format!("Could not read directory {}: {error}", current.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Could not read directory entry: {error}"))?;
        let path = entry.path();
        if path.is_dir() {
            if recursive {
                collect_dir(root, &path, recursive, out)?;
            }
        } else if path.is_file() && is_supported_raster(&path) {
            let rel = path.strip_prefix(root).ok().map(Path::to_path_buf);
            out.push((path, rel));
        }
    }
    Ok(())
}

fn resolve_output_path(
    input: &Path,
    relative: Option<&Path>,
    config: &CliConfig,
) -> Result<PathBuf, String> {
    let ext = config.format.extension();
    if let Some(output_file) = &config.output_file {
        if output_file
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.eq_ignore_ascii_case(ext))
            != Some(true)
        {
            return Err(format!("Output file must end with .{ext}"));
        }
        return Ok(output_file.clone());
    }
    if let Some(out_dir) = &config.out_dir {
        let rel_out = match relative {
            Some(rel) => rel.with_extension(ext),
            None => PathBuf::from(
                input
                    .file_name()
                    .ok_or_else(|| format!("Invalid input filename: {}", input.display()))?,
            )
            .with_extension(ext),
        };
        return Ok(out_dir.join(rel_out));
    }
    Ok(input.with_extension(ext))
}

fn convert_one(
    input: &Path,
    output: &Path,
    format: ExportFormat,
    overwrite: bool,
    options: &VectorizationOptions,
) -> Result<ConversionRecord, String> {
    if output.exists() && !overwrite {
        return Err(format!(
            "Output already exists (use --overwrite to replace): {}",
            output.display()
        ));
    }
    let bytes =
        fs::read(input).map_err(|error| format!("Could not read {}: {error}", input.display()))?;
    let filename = input
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("input.png")
        .to_string();
    let result = vectorize(VectorizationRequest {
        filename,
        bytes,
        options: options.clone(),
    })?;
    validate_svg(&result.svg)?;
    let encoded = export_vector_bytes(&result.svg, format)?;
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| {
                format!("Could not create directory {}: {error}", parent.display())
            })?;
        }
    }
    fs::write(output, &encoded)
        .map_err(|error| format!("Could not write {}: {error}", output.display()))?;

    Ok(ConversionRecord {
        input: input.display().to_string(),
        output: output.display().to_string(),
        format: format.extension().to_string(),
        width: result.width,
        height: result.height,
        shapes: result.shape_count,
        nodes: result.node_count,
        colors: result.color_count,
        svg_bytes: result.svg_bytes,
        output_bytes: encoded.len(),
        raster_fidelity: result.validation.raster_fidelity,
        processing_time_ms: result.processing_time_ms,
    })
}

fn run(config: CliConfig) -> ExitCode {
    let inputs = match collect_inputs(&config.inputs, config.recursive) {
        Ok(files) => files,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    if inputs.is_empty() {
        eprintln!("error: no supported raster images found (PNG, JPEG, WebP, BMP)");
        return ExitCode::FAILURE;
    }
    if config.output_file.is_some() && inputs.len() > 1 {
        eprintln!("error: --output can only be used with a single input file (use --out-dir for batch conversion)");
        return ExitCode::FAILURE;
    }

    let mut summary = CliSummary {
        converted: 0,
        failed: 0,
        results: Vec::with_capacity(inputs.len()),
        errors: Vec::new(),
    };

    for (input, relative) in inputs {
        let output = match resolve_output_path(&input, relative.as_deref(), &config) {
            Ok(path) => path,
            Err(error) => {
                summary.failed += 1;
                if !config.json {
                    eprintln!("FAIL {}: {error}", input.display());
                }
                summary.errors.push(format!("{}: {error}", input.display()));
                continue;
            }
        };
        match convert_one(
            &input,
            &output,
            config.format,
            config.overwrite,
            &config.options,
        ) {
            Ok(record) => {
                summary.converted += 1;
                if !config.json && !config.quiet {
                    println!(
                        "OK   {} -> {} ({:.2}% fidelity, {} shapes, {} nodes, {} B, {} ms)",
                        record.input,
                        record.output,
                        record.raster_fidelity,
                        record.shapes,
                        record.nodes,
                        record.output_bytes,
                        record.processing_time_ms
                    );
                }
                summary.results.push(record);
            }
            Err(error) => {
                summary.failed += 1;
                if !config.json {
                    eprintln!("FAIL {}: {error}", input.display());
                }
                summary.errors.push(format!("{}: {error}", input.display()));
            }
        }
    }

    if config.json {
        match serde_json::to_string_pretty(&summary) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("error: failed to serialize JSON summary: {error}");
                return ExitCode::FAILURE;
            }
        }
    }

    if summary.failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn main() -> ExitCode {
    match parse_args(env::args().skip(1)) {
        Ok(ParseOutcome::Help) => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Ok(ParseOutcome::Version) => {
            println!("vectorlab-cli {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(ParseOutcome::Run(config)) => run(config),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{convert_one, default_options, parse_args, ExportFormat, ParseOutcome};
    use image::{ImageBuffer, Rgba};
    use tempfile::tempdir;

    #[test]
    fn parses_cli_flags_and_inputs() {
        let parsed = parse_args([
            "logo.png",
            "--out-dir",
            "./svgs",
            "--format",
            "pdf",
            "--mode",
            "max-precision",
            "--preset",
            "line-art",
            "--background",
            "#112233",
            "--symmetry",
            "strong",
            "--overwrite",
            "--json",
        ])
        .unwrap();
        match parsed {
            ParseOutcome::Run(config) => {
                assert_eq!(config.inputs.len(), 1);
                assert_eq!(config.format, ExportFormat::Pdf);
                assert!(config.overwrite);
                assert!(config.json);
                assert_eq!(config.options.background.color.as_deref(), Some("#112233"));
            }
            _ => panic!("expected Run outcome"),
        }
    }

    #[test]
    fn rejects_conflicting_output_flags() {
        assert!(parse_args(["a.png", "-o", "a.svg", "--out-dir", "./out"]).is_err());
    }

    #[test]
    fn converts_synthetic_png_end_to_end() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("square.png");
        let output_svg = dir.path().join("square.svg");
        let output_pdf = dir.path().join("square.pdf");
        let output_dxf = dir.path().join("square.dxf");

        let mut img = ImageBuffer::from_pixel(64, 64, Rgba([255_u8, 255, 255, 255]));
        for y in 16..48 {
            for x in 16..48 {
                img.put_pixel(x, y, Rgba([20_u8, 90, 220, 255]));
            }
        }
        img.save(&input).unwrap();

        let record = convert_one(
            &input,
            &output_svg,
            ExportFormat::Svg,
            false,
            &default_options(),
        )
        .unwrap();
        assert_eq!(record.width, 64);
        assert_eq!(record.height, 64);
        assert!(record.shapes >= 1);
        let svg = std::fs::read_to_string(&output_svg).unwrap();
        assert!(svg.contains("<svg"));
        assert!(!svg.contains("<image"));

        convert_one(
            &input,
            &output_pdf,
            ExportFormat::Pdf,
            false,
            &default_options(),
        )
        .unwrap();
        assert!(std::fs::read(&output_pdf).unwrap().starts_with(b"%PDF-1.4"));

        convert_one(
            &input,
            &output_dxf,
            ExportFormat::Dxf,
            false,
            &default_options(),
        )
        .unwrap();
        assert!(std::fs::read_to_string(&output_dxf)
            .unwrap()
            .contains("ENTITIES"));
    }
}
