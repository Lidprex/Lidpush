import { useEffect, useState } from "react";

/** Short greeting shown right after sign-in. */
export function Welcome({ name }: { name: string }) {
  const [visible, setVisible] = useState(true);

  useEffect(() => {
    const timer = window.setTimeout(() => setVisible(false), 1800);
    return () => window.clearTimeout(timer);
  }, []);

  if (!visible) return null;

  return (
    <div role="status" style={{ position: "fixed", inset: 0, zIndex: 900, pointerEvents: "none", display: "grid", placeItems: "center" }}>
      <style>{"@keyframes welcome{0%{opacity:0;transform:translateY(12px)}20%,75%{opacity:1;transform:none}100%{opacity:0}}@media (prefers-reduced-motion:reduce){.welcome{animation:none!important}}"}</style>
      <div className="welcome" style={{ animation: "welcome 1.8s ease forwards", padding: "16px 28px", background: "var(--bg)", border: "1px solid var(--accent)", borderRadius: "var(--radius)", fontSize: 18 }}>
        Welcome, {name}
      </div>
    </div>
  );
}
