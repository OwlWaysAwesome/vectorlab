const RASTER_DATA_URI = /data:image\/(?:png|jpe?g|webp|bmp|gif|tiff?)/i;

export function validateVectorSvg(svg: string): { valid: boolean; reason?: string } {
  if (!svg.trim().startsWith("<") || !/<svg[\s>]/i.test(svg)) {
    return { valid: false, reason: "Missing SVG root element" };
  }
  if (/<image[\s>]/i.test(svg)) {
    return { valid: false, reason: "Raster <image> elements are forbidden" };
  }
  if (RASTER_DATA_URI.test(svg)) {
    return { valid: false, reason: "Raster data URIs are forbidden" };
  }
  if (!/<(?:path|circle|ellipse|rect|polygon|polyline|line)[\s>]/i.test(svg)) {
    return { valid: false, reason: "No vector geometry found" };
  }
  return { valid: true };
}

export function svgToUrl(svg: string): string {
  return URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  return `${(bytes / 1024).toFixed(bytes < 10_240 ? 1 : 0)} KB`;
}

export function downloadSvg(svg: string, filename: string): void {
  const link = document.createElement("a");
  link.href = svgToUrl(svg);
  link.download = `${filename.replace(/\.[^.]+$/, "") || "vectorlab"}.svg`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 500);
}

