import { ShieldCheck, Cpu, X, Layers } from "lucide-react";

interface AboutModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export function AboutModal({ isOpen, onClose }: AboutModalProps) {
  if (!isOpen) return null;

  return (
    <div className="modal-backdrop" onClick={onClose} role="dialog" aria-modal="true" aria-labelledby="about-title">
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <div className="modal-brand">
            <div className="brand-mark" aria-hidden="true"><span /></div>
            <div>
              <h2 id="about-title">VectorLab</h2>
              <span className="modal-version">Version 1.0.0 · Local Desktop Engine</span>
            </div>
          </div>
          <button className="icon-button" aria-label="Close" onClick={onClose}>
            <X size={16} />
          </button>
        </div>
        <div className="modal-body">
          <p className="modal-lead">
            High-fidelity raster-to-vector reconstruction for logos, icons, and graphics.
          </p>
          <div className="modal-features">
            <div className="modal-feature">
              <ShieldCheck size={18} className="feature-icon" />
              <div>
                <strong>Offline by Design</strong>
                <span>Runs entirely on your device. No network calls, telemetry, or cloud dependencies.</span>
              </div>
            </div>
            <div className="modal-feature">
              <Cpu size={18} className="feature-icon" />
              <div>
                <strong>Deterministic Geometry</strong>
                <span>Reconstructs clean, editable SVG shapes using computational geometry and computer vision—no hallucinating generative AI.</span>
              </div>
            </div>
            <div className="modal-feature">
              <Layers size={18} className="feature-icon" />
              <div>
                <strong>Production Quality</strong>
                <span>Semantic circle, rect, polygon, and stroke extraction with subpixel fidelity.</span>
              </div>
            </div>
          </div>
        </div>
        <div className="modal-footer">
          <span className="modal-copyright">VectorLab V1 · Offline Desktop Application</span>
          <button className="button button-primary" onClick={onClose}>Done</button>
        </div>
      </div>
    </div>
  );
}
