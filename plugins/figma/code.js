figma.showUI(__html__, { width: 380, height: 540, themeColors: true });

figma.ui.onmessage = async (msg) => {
  if (msg.type === "export-selection") {
    const selection = figma.currentPage.selection;
    if (selection.length === 0) {
      figma.ui.postMessage({
        type: "selection-error",
        message: "Select a raster layer or frame in Figma first, or drop an image below.",
      });
      return;
    }
    try {
      const target = selection[0];
      const pngBytes = await target.exportAsync({ format: "PNG", constraint: { type: "SCALE", value: 1 } });
      figma.ui.postMessage({
        type: "selection-bytes",
        filename: `${target.name || "selection"}.png`,
        bytes: Array.from(pngBytes),
      });
    } catch (error) {
      figma.ui.postMessage({
        type: "selection-error",
        message: `Could not export selected layer: ${String(error)}`,
      });
    }
    return;
  }

  if (msg.type === "insert-svg") {
    try {
      const node = figma.createNodeFromSvg(msg.svg);
      node.name = msg.name || "VectorLab Vector";
      const selection = figma.currentPage.selection;
      if (selection.length > 0 && "x" in selection[0] && "y" in selection[0] && "width" in selection[0]) {
        node.x = selection[0].x + selection[0].width + 32;
        node.y = selection[0].y;
      } else {
        node.x = Math.round(figma.viewport.center.x - node.width / 2);
        node.y = Math.round(figma.viewport.center.y - node.height / 2);
      }
      figma.currentPage.appendChild(node);
      figma.currentPage.selection = [node];
      figma.viewport.scrollAndZoomIntoView([node]);
      figma.notify(`Inserted ${node.name} (${msg.shapes ?? "?"} shapes)`);
    } catch (error) {
      figma.ui.postMessage({
        type: "insert-error",
        message: `Failed to insert SVG into Figma: ${String(error)}`,
      });
    }
  }
};
