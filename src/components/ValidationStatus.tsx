import type { ValidationResult } from "../types/vectorization";

interface ValidationStatusProps {
  pending: boolean;
  validation: ValidationResult | null;
  compact?: boolean;
}

export function ValidationStatus({ pending, validation, compact = false }: ValidationStatusProps) {
  if (pending) {
    return <div className={`fidelity-status pending ${compact ? "compact" : ""}`}><span>Raster Fidelity</span><strong>Calculating…</strong></div>;
  }
  if (!validation) {
    return <div className={`fidelity-status empty ${compact ? "compact" : ""}`}><span>Raster Fidelity</span><strong>—</strong></div>;
  }
  return (
    <div className={`fidelity-status ${compact ? "compact" : ""}`} title="How closely the vector result matches the source raster.">
      <span>Raster Fidelity</span>
      <strong>{validation.rasterFidelity.toFixed(2)}%</strong>
    </div>
  );
}
