import { describe, expect, it } from "vitest";
import { bytesToBase64, toRegionsSvg, toWireframeSvg, validateVectorSvg } from "./svg";

describe("validateVectorSvg", () => {
  it("accepts genuine vector geometry", () => {
    expect(validateVectorSvg('<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0L1 1"/></svg>').valid).toBe(true);
  });

  it("rejects embedded raster image elements", () => {
    const result = validateVectorSvg('<svg><image href="asset.png"/></svg>');
    expect(result.valid).toBe(false);
  });

  it("rejects raster data URIs even inside masks", () => {
    const result = validateVectorSvg('<svg><mask><use href="data:image/png;base64,AAAA"/></mask><path d="M0 0"/></svg>');
    expect(result.valid).toBe(false);
  });

  it("rejects active SVG elements, inline event handlers, and scriptable URIs", () => {
    expect(validateVectorSvg('<svg><script>alert(1)</script><path d="M0 0"/></svg>').valid).toBe(false);
    expect(validateVectorSvg('<svg><foreignObject><div/></foreignObject><path d="M0 0"/></svg>').valid).toBe(false);
    expect(validateVectorSvg('<svg onload="alert(1)"><path d="M0 0"/></svg>').valid).toBe(false);
    expect(validateVectorSvg('<svg><a href="javascript:alert(1)"><path d="M0 0"/></a></svg>').valid).toBe(false);
  });

  it("encodes binary payloads and generates wireframe/regions SVGs cleanly", () => {
    expect(bytesToBase64(new Uint8Array([72, 105]))).toBe("SGk=");
    const sample = '<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0L10 10"/></svg>';
    expect(toWireframeSvg(sample)).toContain("fill:none!important");
    expect(toRegionsSvg(sample)).toContain("stroke:#ffd166!important");
  });
});

