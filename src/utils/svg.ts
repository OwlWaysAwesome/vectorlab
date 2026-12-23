const RASTER_DATA_URI = /data:image\/(?:png|jpe?g|webp|bmp|gif|tiff?)/i;
const FORBIDDEN_ACTIVE_ELEMENT = /<\s*(?:script|foreignObject|iframe|object|embed)[\s>/]/i;
const INLINE_EVENT_HANDLER = /\son[a-z]+\s*=/i;
const SCRIPTABLE_URI = /(?:javascript|vbscript)\s*:/i;

export function validateVectorSvg(svg: string): { valid: boolean; reason?: string } {
  if (!svg.trim().startsWith("<") || !/<svg[\s>]/i.test(svg)) {
    return { valid: false, reason: "Missing SVG root element" };
  }
  if (/<image[\s>]/i.test(svg)) {
    return { valid: false, reason: "Raster <image> elements are forbidden" };
  }
  if (FORBIDDEN_ACTIVE_ELEMENT.test(svg)) {
    return { valid: false, reason: "Active or embedded SVG elements are forbidden" };
  }
  if (INLINE_EVENT_HANDLER.test(svg)) {
    return { valid: false, reason: "Inline event handlers are forbidden" };
  }
  if (SCRIPTABLE_URI.test(svg)) {
    return { valid: false, reason: "Scriptable URI schemes are forbidden" };
  }
  if (RASTER_DATA_URI.test(svg)) {
    return { valid: false, reason: "Raster data URIs are forbidden" };
  }
  if (!/<(?:path|circle|ellipse|rect|polygon|polyline|line)[\s>]/i.test(svg)) {
    return { valid: false, reason: "No vector geometry found" };
  }
  return { valid: true };
}

export function bytesToBase64(bytes: Uint8Array): string {
  const chunkSize = 0x8000;
  const parts: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    const chunk = bytes.subarray(offset, offset + chunkSize);
    let binary = "";
    for (let i = 0; i < chunk.length; i++) {
      binary += String.fromCharCode(chunk[i]);
    }
    parts.push(binary);
  }
  return btoa(parts.join(""));
}

function injectSvgStyle(svg: string, css: string): string {
  const styleTag = `<style>${css}</style>`;
  return svg.replace(/<svg\b[^>]*>/i, (match) => `${match}${styleTag}`);
}

export function toWireframeSvg(svg: string): string {
  return injectSvgStyle(
    svg,
    "path,circle,ellipse,rect,polygon,polyline,line{fill:none!important;stroke:#68dfff!important;stroke-width:1.15px!important;stroke-opacity:0.95!important;vector-effect:non-scaling-stroke!important;}",
  );
}

export function toRegionsSvg(svg: string): string {
  return injectSvgStyle(
    svg,
    "path,circle,ellipse,rect,polygon,polyline,line{fill-opacity:0.65!important;stroke:#ffd166!important;stroke-width:1.1px!important;stroke-opacity:0.95!important;vector-effect:non-scaling-stroke!important;}",
  );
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

