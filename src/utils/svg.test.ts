import { describe, expect, it } from "vitest";
import { validateVectorSvg } from "./svg";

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
});

