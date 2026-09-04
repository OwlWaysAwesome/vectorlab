import { CircleDotDashed, Layers3, ScanSearch, Spline, SplitSquareVertical, Waypoints } from "lucide-react";
import type { InspectorMode } from "../types/vectorization";

interface ModeRailProps {
  value: InspectorMode;
  onChange: (value: InspectorMode) => void;
}

const modes: Array<{ value: InspectorMode; label: string; icon: typeof Layers3 }> = [
  { value: "artwork", label: "Artwork", icon: Layers3 },
  { value: "paths", label: "Paths", icon: Spline },
  { value: "nodes", label: "Nodes", icon: Waypoints },
  { value: "regions", label: "Regions", icon: ScanSearch },
  { value: "geometry", label: "Geometry", icon: CircleDotDashed },
  { value: "difference", label: "Difference", icon: SplitSquareVertical },
];

export function ModeRail({ value, onChange }: ModeRailProps) {
  return (
    <nav className="mode-rail" aria-label="Inspector modes">
      {modes.map(({ value: mode, label, icon: Icon }) => (
        <button key={mode} className={value === mode ? "active" : ""} onClick={() => onChange(mode)} title={label}>
          <Icon size={18} />
          <span>{label}</span>
        </button>
      ))}
    </nav>
  );
}
