import { useEffect, useState } from "react";

type Props<R> = {
  repos: R[];
  loading: boolean;
  onPick: (repo: R) => void;
  onClose: () => void;
};

const SHOWN = 100;

/** Asks for a repository when a folder could not be matched to one. */
export function RepoPicker<R extends { id: number; full_name: string }>({ repos, loading, onPick, onClose }: Props<R>) {
  const [query, setQuery] = useState("");
  const needle = query.trim().toLowerCase();
  const matches = repos.filter(r => r.full_name.toLowerCase().includes(needle)).slice(0, SHOWN);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div onClick={onClose} style={{ position: "fixed", inset: 0, zIndex: 1000, background: "rgba(0,0,0,0.6)", display: "grid", placeItems: "center" }}>
      <div role="dialog" aria-label="Select a repository" onClick={e => e.stopPropagation()}
        style={{ width: 420, maxWidth: "90vw", background: "var(--bg)", border: "1px solid var(--accent)", borderRadius: "var(--radius)", padding: 12 }}>
        <div style={{ fontSize: 13, marginBottom: 8 }}>No matching repository found. Select one:</div>
        <input autoFocus value={query} onChange={e => setQuery(e.target.value)} placeholder="Search repositories"
          style={{ width: "100%", boxSizing: "border-box", padding: 8, marginBottom: 8 }} />
        <div style={{ maxHeight: 300, overflowY: "auto" }}>
          {matches.map(repo => (
            <button key={repo.id} onClick={() => onPick(repo)}
              style={{ display: "block", width: "100%", textAlign: "left", padding: "8px 6px", background: "transparent", border: "none", color: "inherit", cursor: "pointer" }}>
              {repo.full_name}
            </button>
          ))}
          {matches.length === 0 && <div style={{ padding: 8, fontSize: 12 }}>{loading ? "Loading…" : "No results"}</div>}
        </div>
      </div>
    </div>
  );
}
