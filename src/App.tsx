import { useState, useEffect, useCallback, useRef, useMemo } from "react";
import { invoke } from "@tauri-apps/api/core";
import appIcon from "./icon.png";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as shellOpen } from '@tauri-apps/plugin-shell';
import { API, GitHubUser, Repo, PushResult, PushRecord, ListedFile, RepoDetectionResult } from "./lib/api";
import { notify } from "./lib/notify";
import { t, Lang, LANG_NAMES } from "./i18n";
import { changelog } from "./data/changelog";
import {
  Github, Upload, RefreshCw, Search, ChevronRight, ChevronLeft,
  Star, Lock, Unlock, Clock, FileCode, Shield,
  Trash2, FolderOpen, Settings, LogOut, X, Minus,
  Square, Check, AlertCircle, Globe, Zap, History,
  HelpCircle, PanelRightClose, PanelRightOpen,
  Building2, BookOpen, Bug, ExternalLink, ArrowRight,
} from "lucide-react";

function tf(tr: (k: string) => string, key: string, fallback: string): string {
  const val = tr(key);
  return val === key ? fallback : val;
}

interface PushProgressState {
  percent: number;
  message: string;
  phase: string;
}

function isForcePushError(msg: string | null | undefined): boolean {
  if (!msg) return false;
  const lower = msg.toLowerCase();
  return lower.includes("force push required")
    || lower.includes("notfastforward")
    || lower.includes("non-fast-forward")
    || lower.includes("failed to push some refs")
    || lower.includes("reference (4)")
    || lower.includes("contains commits that are not present locally");
}

function formatPushLog(phase: string, message: string): string {
  const labels: Record<string, string> = {
    cleaning: "Cleaning",
    copying: "Copying",
    git: "Git",
    pushing: "Uploading",
    preparing: "Preparing",
  };
  return `${labels[phase] ?? phase}: ${message}`;
}

const COMMON_KEEP_NAMES = new Set([
  "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lockb",
  ".env.example", ".env.sample", "favicon.ico", "tsconfig.json",
  ".gitignore", "Dockerfile", "docker-compose.yml", "composer.lock",
  "go.sum", "Cargo.lock", "Gemfile.lock", "gradlew", "Makefile",
  "README.md", "vite.config.ts", "next.config.js", "webpack.config.js",
]);

function rankSuggestions(query: string, files: ListedFile[], keep: Set<string>): ListedFile[] {
  const q = query.trim().toLowerCase();
  const available = files.filter(f => !keep.has(f.name.toLowerCase()) && !keep.has(f.path.toLowerCase()) && f.name && f.name.trim());
  if (!q) {
    const sorted = [...available].sort((a, b) => {
      const aDepth = depthOf(a.path), bDepth = depthOf(b.path);
      if (aDepth !== bDepth) return aDepth - bDepth;
      const aRoot = a.name.indexOf("/") === -1;
      if (aRoot !== (b.name.indexOf("/") === -1)) return aRoot ? -1 : 1;
      const ca = COMMON_KEEP_NAMES.has(a.name) ? 0 : 1;
      const cb = COMMON_KEEP_NAMES.has(b.name) ? 0 : 1;
      if (ca !== cb) return ca - cb;
      return a.name.localeCompare(b.name);
    });
    return sorted.slice(0, 14);
  }
  const scored = available.map(f => {
    const name = f.name.toLowerCase();
    const path = f.path.toLowerCase();
    let score = 5;
    if (name === q) score = 0;
    else if (name.startsWith(q)) score = 1;
    else if (name.includes(q)) score = 2;
    else if (path.includes(q)) score = 3;
    else return null;
    if (COMMON_KEEP_NAMES.has(f.name) && (score === 2 || score === 3)) score -= 1;
    return { f, score };
  }).filter((x): x is { f: ListedFile; score: number } => x !== null)
    .sort((a, b) => a.score - b.score || a.f.path.length - b.f.path.length)
    .slice(0, 14)
    .map(x => x.f);
  return scored;
}

function depthOf(p: string): number {
  return p.split("/").length - 1;
}

function toKeepSet(tokens: string[]): Set<string> {
  return new Set(tokens.map(t => t.toLowerCase()).filter(Boolean));
}

function Titlebar({ lang, onLangChange, user, onLogout, t: tr, onShowHelp }: {
  lang: Lang;
  onLangChange: (l: Lang) => void;
  user: GitHubUser | null;
  onLogout: () => void;
  t: (k: string) => string;
  onShowHelp: () => void;
}) {
  const [showLang, setShowLang] = useState(false);
  const [showLogoutConfirm, setShowLogoutConfirm] = useState(false);
  const langRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!showLang) return;
    const onClick = (e: MouseEvent) => {
      if (langRef.current && !langRef.current.contains(e.target as Node)) {
        setShowLang(false);
      }
    };
    document.addEventListener("mousedown", onClick);
    return () => document.removeEventListener("mousedown", onClick);
  }, [showLang]);

  return (
    <div
      data-tauri-drag-region
      style={{
        height: 40,
        background: "var(--titlebar)",
        display: "flex",
        alignItems: "center",
        padding: "0 0 0 12px",
        gap: 8,
        flexShrink: 0,
        position: "relative",
      }}
    >
   <div style={{
        position: "absolute",
        bottom: 0,
        left: 0,
        right: 0,
        height: "1px",
        background: "var(--border)",
        pointerEvents: "none"
      }} />
      <div style={{ display: "flex", alignItems: "center", gap: 6, pointerEvents: "none" }}>
        <img src={appIcon} alt="LidPush Logo" width="16" height="16" style={{ objectFit: "contain" }} />
        <span style={{ fontWeight: 700, fontSize: 13, letterSpacing: "-0.2px", color: "var(--text)" }}>
          LidPush
        </span>
      </div>

      <div data-tauri-drag-region style={{ flex: 1, height: "100%" }} />
      <div style={{ display: "flex", alignItems: "center", gap: 8, height: "100%" }}>
        {user && (
          <button
            onClick={onShowHelp}
            title={tr("help_button_title")}
            style={{
              background: "transparent",
              border: "none",
              borderRadius: 6,
              width: 28,
              height: 28,
              color: "var(--text2)",
              cursor: "pointer",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              padding: 0,
              transition: "all 0.15s",
            }}
            onMouseEnter={e => {
              (e.currentTarget as HTMLElement).style.background = "var(--surface2)";
              (e.currentTarget as HTMLElement).style.color = "var(--accent)";
            }}
            onMouseLeave={e => {
              (e.currentTarget as HTMLElement).style.background = "transparent";
              (e.currentTarget as HTMLElement).style.color = "var(--text2)";
            }}
          >
            <HelpCircle size={14} />
          </button>
        )}

        <div ref={langRef} style={{ position: "relative" }}>
          <button
            onClick={() => setShowLang(!showLang)}
            title={tr("language")}
            style={{
              background: "transparent",
              border: "none",
              borderRadius: 6,
              width: 28,
              height: 28,
              color: "var(--text2)",
              cursor: "pointer",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              padding: 0,
              transition: "all 0.15s",
            }}
            onMouseEnter={e => {
              (e.currentTarget as HTMLElement).style.background = "var(--surface2)";
              (e.currentTarget as HTMLElement).style.color = "var(--accent)";
            }}
            onMouseLeave={e => {
              (e.currentTarget as HTMLElement).style.background = "transparent";
              (e.currentTarget as HTMLElement).style.color = "var(--text2)";
            }}
          >
            <Globe size={14} />
          </button>
          {showLang && (
            <div style={{
              position: "absolute", top: "calc(100% + 6px)", right: 0,
              background: "var(--surface)", border: "1px solid var(--border2)",
              borderRadius: 8, overflow: "hidden", zIndex: 100, minWidth: 120,
              boxShadow: "0 10px 25px rgba(0,0,0,0.4)",
            }}>
              {Object.entries(LANG_NAMES).map(([code, name]) => (
                <button
                  key={code}
                  onClick={() => { onLangChange(code as Lang); setShowLang(false); }}
                  style={{
                    display: "block", width: "100%", padding: "10px 14px",
                    background: lang === code ? "var(--surface2)" : "transparent",
                    border: "none", color: lang === code ? "var(--accent)" : "var(--text2)",
                    cursor: "pointer", textAlign: "left", fontSize: 12,
                    fontFamily: "inherit",
                    transition: "all 0.1s",
                  }}
                  onMouseEnter={e => {
                    if (lang !== code) (e.currentTarget as HTMLElement).style.background = "var(--surface2)";
                  }}
                  onMouseLeave={e => {
                    if (lang !== code) (e.currentTarget as HTMLElement).style.background = "transparent";
                  }}
                >
                  {name}
                </button>
              ))}
            </div>
          )}

        </div>

        {user && (
          <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
            <img src={user.avatar_url} alt="" width={22} height={22}
              style={{ borderRadius: "50%", border: "1px solid var(--border2)" }} />
            <span style={{ fontSize: 11, color: "var(--text2)" }}>{user.login}</span>
            <button
              onClick={() => setShowLogoutConfirm(true)}
              title={tr("sign_out")}
              style={{
                background: "none", border: "none", cursor: "pointer",
                color: "var(--text3)", padding: 2, display: "flex",
              }}
            >
              <LogOut size={12} />
            </button>
          </div>
        )}

        <div style={{ display: "flex", height: "100%", alignSelf: "stretch" }}>
          {[
            { id: "minimize", icon: <Minus size={12} strokeWidth={1.5} />, cmd: "minimize" },
            { id: "maximize", icon: <Square size={11} strokeWidth={1.5} />, cmd: "maximize" },
            { id: "close",    icon: <X size={13} strokeWidth={1.5} />,    cmd: "close", danger: true },
          ].map(btn => (
            <button
              key={btn.id}
              onClick={async () => {
                const win = getCurrentWindow();
                if (btn.cmd === "minimize") win.minimize();
                else if (btn.cmd === "maximize") win.toggleMaximize();
                else win.close();
              }}
              style={{
                width: 40, height: "100%", borderRadius: 0,
                background: "transparent",
                border: "none",
                display: "flex", alignItems: "center", justifyContent: "center",
                cursor: "pointer",
                color: "var(--text2)",
                transition: "background-color 0.08s, color 0.08s",
              }}
              onMouseEnter={e => {
                (e.currentTarget as HTMLElement).style.background =
                  btn.danger ? "#e81123" : "rgba(255,255,255,0.06)";
                (e.currentTarget as HTMLElement).style.color =
                  btn.danger ? "#ffffff" : "var(--text)";
              }}
              onMouseLeave={e => {
                (e.currentTarget as HTMLElement).style.background = "transparent";
                (e.currentTarget as HTMLElement).style.color = "var(--text2)";
              }}
            >
              {btn.icon}
            </button>
          ))}
        </div>
      </div>

      {showLogoutConfirm && (
        <div
          onClick={() => setShowLogoutConfirm(false)}
          style={{
            position: "fixed", top: 40, left: 0, right: 0, bottom: 0, background: "rgba(0,0,0,0.6)",
            display: "flex", alignItems: "center", justifyContent: "center", zIndex: 200,
          }}
        >
          <div
            onClick={e => e.stopPropagation()}
            className="fade-in"
            style={{
              background: "var(--surface)",
              border: "1px solid var(--border2)",
              borderRadius: "var(--radius-lg)",
              padding: "28px 32px",
              width: 360,
            }}
          >
            <h2 style={{ fontSize: 16, fontWeight: 700, marginBottom: 8, color: "var(--text)" }}>
              {tr("logout_confirm_title")}
            </h2>
            <p style={{ fontSize: 12, color: "var(--text2)", marginBottom: 24, lineHeight: 1.4 }}>
              {tr("logout_confirm_msg")}
            </p>
            <div style={{ display: "flex", gap: 10 }}>
              <button
                onClick={() => setShowLogoutConfirm(false)}
                style={{ ...btnStyle("secondary"), flex: 1, padding: "10px 0", fontFamily: "inherit", fontSize: 12 }}
              >
                {tr("logout_cancel_btn")}
              </button>
              <button
                onClick={() => {
                  setShowLogoutConfirm(false);
                  onLogout();
                }}
                style={{
                  ...btnStyle("primary"),
                  background: "var(--red)",
                  borderColor: "var(--red)",
                  color: "#fff",
                  flex: 1,
                  padding: "10px 0",
                  fontFamily: "inherit",
                  fontSize: 12,
                }}
                onMouseEnter={e => {
                  e.currentTarget.style.background = "#ff7675";
                  e.currentTarget.style.borderColor = "#ff7675";
                }}
                onMouseLeave={e => {
                  e.currentTarget.style.background = "var(--red)";
                  e.currentTarget.style.borderColor = "var(--red)";
                }}
              >
                {tr("logout_confirm_btn")}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}


function AuthScreen({ onAuth, tr }: {
  onAuth: (user?: GitHubUser | null, repo?: string | null) => void;
  tr: (k: string) => string;
}) {
  const [mode, setMode] = useState<"github" | "pat" | null>(null);
  const [loading, setLoading] = useState(false);
  const [success, setSuccess] = useState(false);
  const [successUser, setSuccessUser] = useState<GitHubUser | null>(null);
  const [successRepo, setSuccessRepo] = useState<string | null>(null);
  const [authError, setAuthError] = useState<string | null>(null);
  const [patToken, setPatToken] = useState("");
  const signInInProgressRef = useRef(false);
  const pollIntervalRef = useRef<number | null>(null);
  const pollTimeoutRef = useRef<number | null>(null);

  const clearOAuthTimers = useCallback(() => {
    if (pollIntervalRef.current !== null) {
      clearInterval(pollIntervalRef.current);
      pollIntervalRef.current = null;
    }
    if (pollTimeoutRef.current !== null) {
      clearTimeout(pollTimeoutRef.current);
      pollTimeoutRef.current = null;
    }
  }, []);

  const cancelSignIn = useCallback(async () => {
    await invoke("set_tray_auth_state", { authState: "signed-out" }).catch(() => {});
    clearOAuthTimers();
    signInInProgressRef.current = false;
    setLoading(false);
    setAuthError(null);
    await invoke("show_main_window_command");
  }, [clearOAuthTimers]);

  const completeSignIn = useCallback(async () => {
    clearOAuthTimers();
    await invoke("set_tray_auth_state", { authState: "signed-in" }).catch(() => {});
    try {
      const status = await API.getAuthStatus();
      if (status.authenticated && status.user) {
        setSuccessUser(status.user);
        setSuccessRepo(status.repo);
        setSuccess(true);
        setLoading(false);
        signInInProgressRef.current = false;
        await invoke("show_main_window_command");
      }
    } catch (e) {
      console.error("Failed to complete authentication:", e);
    }
  }, [clearOAuthTimers]);

  useEffect(() => {
    let unlistenCancel: (() => void) | null = null;
    let unlistenComplete: (() => void) | null = null;
    let unlistenError: (() => void) | null = null;
    listen<any>("lidpush-auth-cancel", cancelSignIn).then(fn => {
      unlistenCancel = fn;
    });
    listen<any>("lidpush-auth-complete", completeSignIn).then(fn => {
      unlistenComplete = fn;
    });
    listen<string>("lidpush-auth-error", (event) => {
      clearOAuthTimers();
      setAuthError(event.payload || "Authentication failed");
      setLoading(false);
      signInInProgressRef.current = false;
      void invoke("set_tray_auth_state", { authState: "signed-out" }).catch(() => {});
    }).then(fn => {
      unlistenError = fn;
    });
    return () => {
      clearOAuthTimers();
      unlistenCancel?.();
      unlistenComplete?.();
      unlistenError?.();
    };
  }, [cancelSignIn, completeSignIn, clearOAuthTimers]);

  const handleSignIn = async () => {
    if (signInInProgressRef.current) return;
    signInInProgressRef.current = true;
    setLoading(true);
    setAuthError(null);
    await invoke("set_tray_auth_state", { authState: "signing-in" }).catch(() => {});
    try {
      const result = await API.getOAuthUrl();
      if (result?.url) {
        await shellOpen(result.url);
      } else {
        throw new Error("OAuth URL was not returned");
      }
      pollIntervalRef.current = window.setInterval(async () => {
        try {
          const status = await API.getAuthStatus();
          if (status.authenticated) {
            clearOAuthTimers();
            await invoke("set_tray_auth_state", { authState: "signed-in" }).catch(() => {});
            await invoke("show_main_window_command");
            setSuccessUser(status.user);
            setSuccessRepo(status.repo);
            setSuccess(true);
            setLoading(false);
            signInInProgressRef.current = false;
          }
        } catch (e) {
          console.error("Failed to check authentication status:", e);
        }
      }, 500);
      pollTimeoutRef.current = window.setTimeout(async () => {
        clearOAuthTimers();
        setAuthError("Sign-in timed out. Please try again.");
        setLoading(false);
        signInInProgressRef.current = false;
        await invoke("set_tray_auth_state", { authState: "signed-out" }).catch(() => {});
        await invoke("show_main_window_command");
      }, 120000);
    } catch (e) {
      console.error(e);
      setAuthError(e instanceof Error ? e.message : String(e));
      await invoke("show_main_window_command");
      setLoading(false);
      signInInProgressRef.current = false;
      await invoke("set_tray_auth_state", { authState: "signed-out" }).catch(() => {});
    }
  };

  const handlePatSignIn = async () => {
    const token = patToken.trim();
    if (!token) {
      setAuthError("Paste a personal access token first.");
      return;
    }
    setLoading(true);
    setAuthError(null);
    try {
      const result = await API.authenticatePat(token);
      await invoke("set_tray_auth_state", { authState: "signed-in" }).catch(() => {});
      setSuccessUser(result.user);
      setSuccessRepo(result.repo);
      setSuccess(true);
    } catch (e) {
      setAuthError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    let unlistenTrayLogin: (() => void) | null = null;
    listen("lidpush-tray-login", () => {
      void handleSignIn();
    }).then(fn => { unlistenTrayLogin = fn; });
    return () => {
      unlistenTrayLogin?.();
    };
  }, []);

  if (success) {
    return (
      <div style={{
        flex: 1, display: "flex", alignItems: "center", justifyContent: "center",
        background: "var(--bg)",
      }}>
        <div className="fade-in" style={{
          background: "var(--surface)",
          border: "1px solid var(--border2)",
          borderRadius: var_("--radius-lg"),
          padding: "48px 40px",
          textAlign: "center",
          width: 350,
          boxShadow: "0 10px 30px rgba(0,0,0,0.3)",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          gap: 20,
        }}>
          <div style={{ position: "relative", width: 80, height: 80, display: "flex", alignItems: "center", justifyContent: "center" }}>
            <div className="pulse" style={{
              position: "absolute",
              inset: 0,
              borderRadius: "50%",
              border: "2px solid var(--green)",
              opacity: 0.8,
            }} />
            {successUser?.avatar_url ? (
              <div style={{ position: "relative" }}>
                <img
                  src={successUser.avatar_url}
                  alt=""
                  width={68}
                  height={68}
                  style={{ borderRadius: "50%", border: "2.5px solid var(--green)" }}
                />
                <div style={{
                  position: "absolute",
                  bottom: -2,
                  right: -2,
                  background: "var(--green)",
                  borderRadius: "50%",
                  width: 22,
                  height: 22,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  border: "2px solid var(--surface)",
                }}>
                  <Check size={12} color="#fff" strokeWidth={3} />
                </div>
              </div>
            ) : (
              <div style={{
                background: "rgba(63,174,132,0.15)",
                width: 60,
                height: 60,
                borderRadius: "50%",
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
              }}>
                <Check size={28} color="var(--green)" strokeWidth={2.5} />
              </div>
            )}
          </div>

          <div>
            <h1 style={{ fontSize: 18, fontWeight: 700, letterSpacing: "-0.5px", marginBottom: 6, color: "var(--green)" }}>
              {tr("login_success")}
            </h1>
            <p style={{ fontSize: 13, fontWeight: 600, color: "var(--text)", marginBottom: 8 }}>
              {successUser?.name || successUser?.login}
            </p>
            <p style={{ fontSize: 11, color: "var(--text2)", lineHeight: 1.4 }}>
              {tr("login_desc")}
            </p>
          </div>

          <button
            onClick={() => onAuth(successUser, successRepo)}
            style={{
              width: "100%",
              padding: "12px 0",
              background: "var(--accent)",
              border: "none",
              borderRadius: "var(--radius)",
              color: "#fff",
              fontFamily: "inherit",
              fontSize: 13,
              fontWeight: 600,
              cursor: "pointer",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              gap: 8,
              transition: "all 0.2s",
            }}
            onMouseEnter={e => {
              (e.currentTarget as HTMLElement).style.filter = "brightness(1.06)";
            }}
            onMouseLeave={e => {
              (e.currentTarget as HTMLElement).style.filter = "brightness(1.0)";
            }}
          >
            {tr("continue_button")}
            <ChevronRight size={14} />
          </button>
        </div>
      </div>
    );
  }

  if (mode === "pat") {
    return (
      <div style={{
        flex: 1, display: "flex", alignItems: "center", justifyContent: "center",
        background: "var(--bg)",
      }}>
        <div className="fade-in" style={{
          background: "var(--surface)",
          border: "1px solid var(--border2)",
          borderRadius: var_("--radius-lg"),
          padding: "32px 36px",
          width: 410,
          boxShadow: "0 10px 30px rgba(0,0,0,0.3)",
        }}>
          <h1 style={{ fontSize: 18, marginBottom: 8, color: "var(--text)" }}>
            Personal access token
          </h1>
          <p style={{ fontSize: 11, lineHeight: 1.5, color: "var(--text2)", marginBottom: 16 }}>
            Create a fine-grained token on GitHub. Select your personal account or organization,
            choose repository access, then grant Contents: Read and write and Metadata: Read-only.
          </p>

          <button
            onClick={async () => {
              try {
                await shellOpen("https://github.com/settings/personal-access-tokens/new");
              } catch (e) {
                setAuthError(e instanceof Error ? e.message : String(e));
              }
            }}
            style={{
              width: "100%", padding: "9px 0", marginBottom: 14,
              background: "var(--surface2)", border: "1px solid var(--border2)",
              borderRadius: "var(--radius)", color: "var(--accent)",
              fontFamily: "inherit", fontSize: 11, fontWeight: 600, cursor: "pointer",
            }}
          >
            Open GitHub token settings
          </button>

          <label style={{ display: "block", fontSize: 11, fontWeight: 600, color: "var(--text2)", marginBottom: 6 }}>
            GitHub personal access token
          </label>
          <input
            type="password"
            value={patToken}
            onChange={e => setPatToken(e.target.value)}
            placeholder="github_pat_..."
            autoComplete="off"
            style={{
              width: "100%", padding: "10px 12px", background: "var(--bg)",
              border: "1px solid var(--border2)", borderRadius: "var(--radius)",
              color: "var(--text)", fontFamily: "inherit", fontSize: 12,
              outline: "none", marginBottom: 14,
            }}
          />

          <div style={{
            padding: "10px 12px", borderRadius: "var(--radius)",
            background: "var(--surface2)", border: "1px solid var(--border)",
            fontSize: 10, lineHeight: 1.5, color: "var(--text2)", marginBottom: 14,
          }}>
            Required permissions: <strong>Contents (Read and write)</strong> and
            {" "}<strong>Metadata (Read-only)</strong>. LidPush will identify the token owner
            and automatically detect the accounts and repositories available to this token.
          </div>

          {authError && (
            <p style={{ marginBottom: 12, fontSize: 11, color: "var(--red)", lineHeight: 1.4 }}>
              {authError}
            </p>
          )}

          <button
            onClick={handlePatSignIn}
            disabled={loading}
            style={{
              width: "100%", padding: "12px 0", background: "var(--accent)",
              border: "none", borderRadius: "var(--radius)", color: "#fff",
              fontFamily: "inherit", fontSize: 13, fontWeight: 600,
              cursor: loading ? "not-allowed" : "pointer",
              opacity: loading ? 0.65 : 1,
            }}
          >
            {loading ? "Signing in..." : "Sign in with personal token"}
          </button>
          <button
            onClick={() => {
              setMode(null);
              setAuthError(null);
            }}
            disabled={loading}
            style={{
              width: "100%", padding: "10px 0", marginTop: 10,
              background: "transparent", border: "1px solid var(--border2)",
              borderRadius: "var(--radius)", color: "var(--text2)",
              fontFamily: "inherit", fontSize: 12, cursor: "pointer",
            }}
          >
            Back
          </button>
        </div>
      </div>
    );
  }

  return (
    <div style={{
      flex: 1, display: "flex", alignItems: "center", justifyContent: "center",
      background: "var(--bg)",
    }}>
      <div className="fade-in" style={{
        background: "var(--surface)",
        border: "1px solid var(--border2)",
        borderRadius: var_("--radius-lg"),
        padding: "48px 40px",
        textAlign: "center",
        width: 340,
        boxShadow: "0 10px 30px rgba(0,0,0,0.3)",
      }}>
        <button
          onClick={handleSignIn}
          disabled={loading}
          style={{
            width: "100%",
            padding: "12px 0",
            background: loading ? "var(--surface2)" : "var(--accent)",
            border: "none",
            borderRadius: "var(--radius)",
            color: "#fff",
            fontFamily: "inherit",
            fontSize: 13,
            fontWeight: 600,
            cursor: loading ? "not-allowed" : "pointer",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            gap: 8,
            transition: "all 0.2s",
          }}
        >
          {loading ? (
            <><RefreshCw size={14} className="spinner" /> Waiting for browser...</>
          ) : (
            <><Github size={14} /> {tr("sign_in")}</>
          )}
        </button>

        <button
          onClick={() => setMode("pat")}
          disabled={loading}
          style={{
            width: "100%",
            padding: "12px 0",
            marginTop: 10,
            background: "transparent",
            border: "1px solid var(--border2)",
            borderRadius: "var(--radius)",
            color: "var(--text)",
            fontFamily: "inherit",
            fontSize: 12,
            fontWeight: 600,
            cursor: loading ? "not-allowed" : "pointer",
            opacity: loading ? 0.65 : 1,
          }}
        >
          Use personal token
        </button>

        {loading && (
          <button
            onClick={cancelSignIn}
            style={{
              width: "100%",
              padding: "10px 0",
              marginTop: 10,
              background: "transparent",
              border: "1px solid var(--border2)",
              borderRadius: "var(--radius)",
              color: "var(--text2)",
              fontFamily: "inherit",
              fontSize: 12,
              fontWeight: 600,
              cursor: "pointer",
            }}
          >
            {tr("cancel")}
          </button>
        )}

        {authError && (
          <p style={{ marginTop: 12, fontSize: 11, color: "var(--red)", lineHeight: 1.4 }}>
            {authError}
          </p>
        )}
      </div>
    </div>
  );
}

function Sidebar({
  repos, loading, selected, onSelect, tr,
  user, orgs, orgsLoading, hasMoreOrgs, onLoadMoreOrgs, currentWorkspace, onWorkspaceChange,
  visibilityFilter, setVisibilityFilter,
  sourceFilter, setSourceFilter,
  repoPage, hasMoreRepos, loadingMore, onLoadMore, searchQuery, onSearchChange,
}: {
  repos: Repo[];
  loading: boolean;
  selected: Repo | null;
  onSelect: (r: Repo) => void;
  tr: (k: string) => string;
  user: GitHubUser | null;
  orgs: any[];
  orgsLoading: boolean;
  hasMoreOrgs: boolean;
  onLoadMoreOrgs: () => void;
  currentWorkspace: { type: "personal" | "org"; login: string; avatar_url?: string } | null;
  onWorkspaceChange: (ws: { type: "personal" | "org"; login: string; avatar_url?: string }) => void;
  visibilityFilter: "all" | "public" | "private";
  setVisibilityFilter: (v: "all" | "public" | "private") => void;
  sourceFilter: "all" | "owner" | "contributor";
  setSourceFilter: (s: "all" | "owner" | "contributor") => void;
  repoPage: number;
  hasMoreRepos: boolean;
  loadingMore: boolean;
  onLoadMore: () => void;
  searchQuery: string;
  onSearchChange: (query: string) => void;
}) {
  const [showWorkspaceDropdown, setShowWorkspaceDropdown] = useState(false);

  const activeName = currentWorkspace
    ? (currentWorkspace.type === "personal" ? (user?.name || user?.login) : currentWorkspace.login)
    : "";
  const activeAvatar = currentWorkspace?.avatar_url || user?.avatar_url;

  return (
    <div style={{
      width: 260,
      flexShrink: 0,
      background: "linear-gradient(to bottom, rgba(12, 14, 19, 0.94), rgba(12, 14, 19, 0.72) 100%)",
      borderRight: "1px solid var(--border)",
      display: "flex",
      flexDirection: "column",
      overflow: "hidden",
    }}>
      {currentWorkspace && (
        <div style={{ position: "relative", padding: "12px 12px 4px 12px" }}>
          <button
            onClick={() => setShowWorkspaceDropdown(!showWorkspaceDropdown)}
            style={{
              width: "100%",
              display: "flex",
              alignItems: "center",
              gap: 8,
              padding: "8px 10px",
              background: "var(--surface2)",
              border: "1px solid var(--border)",
              borderRadius: "var(--radius)",
              color: "var(--text)",
              cursor: "pointer",
              textAlign: "left",
              transition: "all 0.15s",
            }}
            onMouseEnter={e => e.currentTarget.style.background = "var(--surface3)"}
            onMouseLeave={e => e.currentTarget.style.background = "var(--surface2)"}
          >
            {activeAvatar && (
              <img src={activeAvatar} alt="" width={18} height={18} style={{ borderRadius: currentWorkspace.type === "personal" ? "50%" : "20%" }} />
            )}
            <span style={{ fontSize: 11, fontWeight: 700, flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
              {activeName}
            </span>
            <ChevronRight size={12} style={{ transform: showWorkspaceDropdown ? "rotate(90deg)" : "rotate(0deg)", transition: "transform 0.15s" }} />
          </button>

          {showWorkspaceDropdown && (
            <div style={{
              position: "absolute",
              top: "100%", left: 12, right: 12,
              background: "var(--surface)",
              border: "1px solid var(--border2)",
              borderRadius: 8,
              boxShadow: "0 10px 25px rgba(0,0,0,0.5)",
              zIndex: 150,
              maxHeight: 200,
              overflowY: "auto",
              marginTop: 4,
            }}>
              {user && (
                <button
                  onClick={() => {
                    onWorkspaceChange({ type: "personal", login: user.login, avatar_url: user.avatar_url });
                    setShowWorkspaceDropdown(false);
                  }}
                  style={{
                    width: "100%", display: "flex", alignItems: "center", gap: 8, padding: "8px 12px",
                    background: currentWorkspace.type === "personal" ? "var(--surface3)" : "transparent",
                    border: "none", color: currentWorkspace.type === "personal" ? "var(--accent)" : "var(--text2)",
                    cursor: "pointer", textAlign: "left", fontSize: 11, fontWeight: 600, transition: "all 0.1s",
                  }}
                  onMouseEnter={e => e.currentTarget.style.background = "var(--surface2)"}
                  onMouseLeave={e => e.currentTarget.style.background = currentWorkspace.type === "personal" ? "var(--surface3)" : "transparent"}
                >
                  <img src={user.avatar_url} alt="" width={14} height={14} style={{ borderRadius: "50%" }} />
                  <span style={{ flex: 1 }}>{user.name || user.login} (Personal)</span>
                </button>
              )}

              {orgs.map(org => (
                <button
                  key={org.id}
                  onClick={() => {
                    onWorkspaceChange({ type: "org", login: org.login, avatar_url: org.avatar_url });
                    setShowWorkspaceDropdown(false);
                  }}
                  style={{
                    width: "100%", display: "flex", alignItems: "center", gap: 8, padding: "8px 12px",
                    background: currentWorkspace.type === "org" && currentWorkspace.login === org.login ? "var(--surface3)" : "transparent",
                    border: "none", color: currentWorkspace.type === "org" && currentWorkspace.login === org.login ? "var(--accent)" : "var(--text2)",
                    cursor: "pointer", textAlign: "left", fontSize: 11, fontWeight: 600, transition: "all 0.1s",
                  }}
                  onMouseEnter={e => e.currentTarget.style.background = "var(--surface2)"}
                  onMouseLeave={e => e.currentTarget.style.background = currentWorkspace.type === "org" && currentWorkspace.login === org.login ? "var(--surface3)" : "transparent"}
                >
                  <img src={org.avatar_url} alt="" width={14} height={14} style={{ borderRadius: "20%" }} />
                  <span style={{ flex: 1 }}>{org.login}</span>
                </button>
              ))}

              {!orgsLoading && hasMoreOrgs && (
                <button
                  onClick={onLoadMoreOrgs}
                  style={{
                    width: "100%", padding: "8px 12px", background: "transparent",
                    border: "none", color: "var(--accent)", cursor: "pointer",
                    textAlign: "left", fontSize: 11, fontWeight: 600,
                  }}
                >
                  {tr("show_more_accounts")}
                </button>
              )}

              {orgsLoading && (
                <div style={{
                  display: "flex", alignItems: "center", justifyContent: "center",
                  gap: 6, padding: "8px", color: "var(--text3)", fontSize: 10,
                }}>
                  <RefreshCw size={10} className="spinner" />
                  {tr("loading_accounts")}
                </div>
              )}

            </div>
          )}
        </div>
      )}

      <div style={{ padding: "8px 12px 4px 12px" }}>
        <div style={{
          background: "var(--surface2)",
          border: "1px solid var(--border)",
          borderRadius: "var(--radius)",
          display: "flex",
          alignItems: "center",
          gap: 8,
          padding: "6px 10px",
        }}>
          <Search size={12} color="var(--text3)" />
          <input
            value={searchQuery}
            onChange={e => onSearchChange(e.target.value)}
            placeholder={tr("search_repos")}
            style={{
              background: "none", border: "none", outline: "none",
              color: "var(--text)", fontSize: 12, width: "100%",
              fontFamily: "inherit",
            }}
          />
        </div>
      </div>

      <div style={{
        padding: "10px 12px 12px 12px",
        display: "flex",
        flexDirection: "column",
        gap: 8,
        borderBottom: "1px solid var(--border)",
        background: "rgba(10,10,26,0.2)",
        position: "relative",
      }}>
        <div style={{
          position: "absolute",
          top: 0,
          left: 0,
          right: 0,
          height: 1,
          background: "var(--border)",
          pointerEvents: "none",
        }} />
        <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          <span style={{ fontSize: 9, color: "var(--text2)", fontWeight: 600, textTransform: "uppercase", letterSpacing: "0.5px" }}>
            {tr("filter_visibility")}
          </span>
          <div style={{
            display: "flex",
            background: "var(--surface)",
            padding: 2,
            borderRadius: 6,
            border: "1px solid var(--border)",
          }}>
            {(["all", "public", "private"] as const).map(vis => (
              <button
                key={vis}
                onClick={() => setVisibilityFilter(vis)}
                style={{
                  flex: 1,
                  background: visibilityFilter === vis ? "var(--surface3)" : "transparent",
                  border: "none",
                  borderRadius: 4,
                  padding: "4px 0",
                  fontSize: 9,
                  fontWeight: 600,
                  color: visibilityFilter === vis ? "var(--accent)" : "var(--text2)",
                  cursor: "pointer",
                  transition: "all 0.2s ease",
                  textAlign: "center",
                  boxShadow: visibilityFilter === vis ? "0 1px 3px rgba(0,0,0,0.3)" : "none",
                }}
              >
                {vis === "all" ? tr("filter_all") : vis === "public" ? tr("filter_public") : tr("filter_private")}
              </button>
            ))}
          </div>
        </div>

        {currentWorkspace?.type === "personal" && (
          <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span style={{ fontSize: 9, color: "var(--text2)", fontWeight: 600, textTransform: "uppercase", letterSpacing: "0.5px" }}>
              {tr("filter_source")}
            </span>
            <div style={{
              display: "flex",
              background: "var(--surface)",
              padding: 2,
              borderRadius: 6,
              border: "1px solid var(--border)",
            }}>
              {(["all", "owner", "contributor"] as const).map(src => (
                <button
                  key={src}
                  onClick={() => setSourceFilter(src)}
                  style={{
                    flex: 1,
                    background: sourceFilter === src ? "var(--surface3)" : "transparent",
                    border: "none",
                    borderRadius: 4,
                    padding: "4px 0",
                    fontSize: 9,
                    fontWeight: 600,
                    color: sourceFilter === src ? "var(--accent)" : "var(--text2)",
                    cursor: "pointer",
                    transition: "all 0.2s ease",
                    textAlign: "center",
                    boxShadow: sourceFilter === src ? "0 1px 3px rgba(0,0,0,0.3)" : "none",
                    whiteSpace: "nowrap",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                  }}
                >
                  {src === "all" ? tr("filter_all") : src === "owner" ? tr("filter_my_repos") : tr("filter_my_contributions")}
                </button>
              ))}
            </div>
          </div>
        )}
      </div>

      <div style={{ flex: 1, overflowY: "auto", padding: "4px 8px" }}>
        {loading && repoPage === 1 ? (
          Array.from({ length: 6 }).map((_, i) => (
            <div key={i} className="skeleton" style={{ height: 56, marginBottom: 4 }} />
          ))
        ) : !loading && repos.length === 0 && searchQuery.trim() ? (
          <div style={{ padding: "28px 12px", textAlign: "center", color: "var(--text2)", fontSize: 10 }}>
            {tr("no_search_results").replace("{query}", searchQuery.trim())}
          </div>
        ) : (
          <>
            {repos.map(repo => (
              <button
                key={repo.id}
                onClick={() => onSelect(repo)}
                style={{
                  width: "100%",
                  padding: "6px 10px",
                  background: selected?.id === repo.id ? "var(--surface3)" : "transparent",
                  border: "1px solid",
                  borderColor: selected?.id === repo.id ? "var(--accent)" : "transparent",
                  borderRadius: "var(--radius)",
                  marginBottom: 2,
                  cursor: "pointer",
                  textAlign: "left",
                  transition: "all 0.1s",
                  display: "flex",
                  flexDirection: "column",
                  gap: 3,
                }}
                onMouseEnter={e => {
                  if (selected?.id !== repo.id)
                    (e.currentTarget as HTMLElement).style.background = "var(--surface2)";
                }}
                onMouseLeave={e => {
                  if (selected?.id !== repo.id)
                    (e.currentTarget as HTMLElement).style.background = "transparent";
                }}
              >
                <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  {repo.private
                    ? <Lock size={10} color="var(--yellow)" />
                    : <Globe size={10} color="var(--accent3)" />
                  }
                  <span style={{
                    fontSize: 11, fontWeight: 600,
                    color: selected?.id === repo.id ? "var(--text)" : "var(--text)",
                    overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap",
                    flex: 1,
                  }}>
                    {repo.name}
                  </span>
                  {repo.language && (
                    <span style={{
                      fontSize: 8, color: "var(--text3)",
                      background: "var(--surface2)",
                      padding: "1px 4px", borderRadius: 3,
                    }}>
                      {repo.language}
                    </span>
                  )}
                  {repo.private && (
                    <span style={{
                      fontSize: 8,
                      color: "var(--yellow)",
                      background: "rgba(217,164,65,0.12)",
                      padding: "1px 4px",
                      borderRadius: 3,
                    }}>
                      {tr("private")}
                    </span>
                  )}
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: 8, paddingLeft: 17 }}>
                  <span style={{ fontSize: 9, color: "var(--text3)", display: "flex", alignItems: "center", gap: 3 }}>
                    <Star size={8} />
                    {repo.stargazers_count}
                  </span>
                  <span style={{ fontSize: 9, color: "var(--text3)" }}>
                    {new Date(repo.updated_at).toLocaleDateString()}
                  </span>
                </div>
              </button>
            ))}

            {hasMoreRepos && (
              <button
                onClick={onLoadMore}
                disabled={loadingMore}
                style={{
                  width: "100%",
                  padding: "8px 0",
                  marginTop: 6,
                  marginBottom: 12,
                  background: "var(--surface2)",
                  border: "1px solid var(--border)",
                  borderRadius: "var(--radius)",
                  color: "var(--accent)",
                  fontSize: 11,
                  fontWeight: 600,
                  cursor: "pointer",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  gap: 6,
                  transition: "all 0.15s",
                }}
                onMouseEnter={e => e.currentTarget.style.background = "var(--surface3)"}
                onMouseLeave={e => e.currentTarget.style.background = "var(--surface2)"}
              >
                {loadingMore ? (
                  <>
                    <RefreshCw size={10} className="spinner" />
                    {tr("loading_more")}
                  </>
                ) : (
                  tr("load_more")
                )}
              </button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function PushProgressModal({
  repo, pushing, result, logs, onCancel, onClose, onOpenRepo, tr
}: {
  repo: Repo;
  pushing: boolean;
  result: PushResult | null;
  logs: string[];
  onCancel: () => void;
  onClose: () => void;
  onOpenRepo: () => void;
  tr: (k: string) => string;
}) {
  const logsEndRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (logsEndRef.current) {
      logsEndRef.current.scrollIntoView({ behavior: "smooth" });
    }
  }, [logs]);

  const progress = result 
    ? ((result.files_pushed / Math.max(result.files_pushed + (result.files_cleaned || 0), 1)) * 100)
    : 0;

  if (result && !pushing) {
    return (
      <div
        onClick={onClose}
        style={{
          position: "fixed", top: 40, left: 0, right: 0, bottom: 0, background: "rgba(0,0,0,0.7)",
          display: "flex", alignItems: "center", justifyContent: "center", zIndex: 200,
          backdropFilter: "blur(8px)",
        }}
      >
        <div
          onClick={e => e.stopPropagation()}
          className="fade-in"
          style={{
            background: "var(--surface)",
            border: `1px solid ${result.success ? "rgba(63,174,132,0.3)" : "rgba(217,103,79,0.3)"}`,
            borderRadius: "var(--radius-lg)",
            padding: "24px 28px",
            width: 420,
            maxHeight: "85vh",
            display: "flex",
            flexDirection: "column",
            gap: 12,
            boxShadow: `0 20px 40px ${result.success ? "rgba(63,174,132,0.15)" : "rgba(217,103,79,0.15)"}`,
            overflow: "hidden",
          }}
        >
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", marginBottom: 6 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <div style={{
                width: 40, height: 40, borderRadius: "50%",
                background: result.success ? "rgba(63,174,132,0.15)" : "rgba(217,103,79,0.15)",
                display: "flex", alignItems: "center", justifyContent: "center",
              }}>
                {result.success ? (
                  <Check size={18} color="var(--green)" strokeWidth={2.5} />
                ) : (
                  <AlertCircle size={18} color="var(--red)" strokeWidth={2} />
                )}
              </div>
              <div>
                <h3 style={{
                  fontSize: 14, fontWeight: 700, margin: 0,
                  color: result.success ? "var(--green)" : "var(--red)",
                }}>
                  {result.success ? tr("push_success") : tr("push_failed")}
                </h3>
                <p style={{ fontSize: 10, color: "var(--text2)", margin: "2px 0 0 0" }}>
                  {repo.name}
                </p>
              </div>
            </div>
            <button
              onClick={onClose}
              style={{
                background: "none", border: "none", cursor: "pointer",
                color: "var(--text3)", padding: 0, display: "flex",
              }}
            >
              <X size={14} />
            </button>
          </div>

          {result.success && (
            <div style={{
              display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8,
              background: "var(--surface2)", borderRadius: "var(--radius)", padding: 10,
              border: "1px solid var(--border)",
            }}>
              <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                <span style={{ fontSize: 9, color: "var(--text3)" }}>Files Pushed</span>
                <span style={{ fontSize: 12, fontWeight: 600, color: "var(--accent)" }}>
                  {result.files_pushed}
                </span>
              </div>
              {result.files_cleaned > 0 && (
                <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                  <span style={{ fontSize: 9, color: "var(--text3)" }}>Cleaned</span>
                  <span style={{ fontSize: 12, fontWeight: 600, color: "var(--accent3)" }}>
                    {result.files_cleaned}
                  </span>
                </div>
              )}
              {result.secrets_blocked > 0 && (
                <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                  <span style={{ fontSize: 9, color: "var(--text3)" }}>Secrets Blocked</span>
                  <span style={{ fontSize: 12, fontWeight: 600, color: "var(--yellow)" }}>
                    {result.secrets_blocked}
                  </span>
                </div>
              )}
              <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                <span style={{ fontSize: 9, color: "var(--text3)" }}>Size Saved</span>
                <span style={{ fontSize: 12, fontWeight: 600, color: "var(--green)" }}>
                  {(result.total_size_mb - result.clean_size_mb)}MB
                </span>
              </div>
            </div>
          )}

          {!result.success && result.error && (
            <div style={{
              background: "rgba(217,103,79,0.08)", borderRadius: "var(--radius)", padding: 10,
              border: "1px solid rgba(217,103,79,0.2)", color: "var(--red)", fontSize: 11,
            }}>
              {result.error}
            </div>
          )}

          {/* Logs */}
          <div style={{
            flex: 1, overflowY: "auto",
            background: "var(--surface2)", borderRadius: "var(--radius)", padding: 10,
            border: "1px solid var(--border)", fontSize: 10, fontFamily: "'JetBrains Mono', ui-monospace, monospace",
            maxHeight: 200,
          }}>
            {logs.map((log, i) => (
              <div key={i} style={{ marginBottom: 2, lineHeight: 1.4 }}>
                <span style={{ color: getLogColor(log) }}>{log}</span>
              </div>
            ))}
            <div ref={logsEndRef} />
          </div>

          <div style={{ display: "flex", gap: 8 }}>
            {result.success && (
              <button onClick={onOpenRepo} style={{ ...btnStyle("primary"), flex: 1, padding: "8px 0", fontSize: 11 }}>
                <Github size={12} /> {tr("open_repo_github")}
              </button>
            )}
            <button onClick={onClose} style={{ ...btnStyle("secondary"), flex: result.success ? 1 : undefined, width: !result.success ? "100%" : undefined, padding: "8px 16px", fontSize: 11 }}>
              {tr("close")}
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div
      style={{
        position: "fixed", top: 40, left: 0, right: 0, bottom: 0, background: "rgba(0,0,0,0.7)",
        display: "flex", alignItems: "center", justifyContent: "center", zIndex: 200,
        backdropFilter: "blur(8px)",
      }}
    >
      <div
        onClick={e => e.stopPropagation()}
        className="fade-in"
        style={{
          background: "var(--surface)",
          border: "1px solid var(--border2)",
          borderRadius: "var(--radius-lg)",
          padding: "24px 28px",
          width: 500,
          maxHeight: "90vh",
          display: "flex",
          flexDirection: "column",
          gap: 14,
          boxShadow: "0 20px 40px rgba(0,0,0,0.4)",
          overflow: "hidden",
        }}
      >
        <div>
          <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 6 }}>
            <RefreshCw size={14} className="spinner" color="var(--accent)" />
            <h3 style={{ fontSize: 13, fontWeight: 700, margin: 0, color: "var(--accent)" }}>
              {tr("pushing")} {repo.name}
            </h3>
          </div>
          <p style={{ fontSize: 10, color: "var(--text2)", margin: 0, marginBottom: 2 }}>
            {repo.html_url}
          </p>
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <span style={{ fontSize: 10, color: "var(--text2)" }}>{tr("upload_progress")}</span>
            <span style={{ fontSize: 10, fontWeight: 600, color: "var(--accent)", fontFamily: "'JetBrains Mono', ui-monospace, monospace" }}>
              {Math.round(progress)}%
            </span>
          </div>
          <div style={{
            width: "100%", height: 8, background: "var(--surface2)",
            borderRadius: "var(--radius)", overflow: "hidden", border: "1px solid var(--border)",
            boxShadow: "inset 0 1px 3px rgba(0,0,0,0.2)",
          }}>
            <div style={{
              height: "100%", background: "var(--accent)",
              width: `${progress}%`, transition: "width 0.3s ease-out",
            }} />
          </div>
        </div>

        <div style={{
          background: "var(--surface2)", borderRadius: "var(--radius)", padding: 10,
          border: "1px solid var(--border)", fontSize: 10, fontFamily: "'JetBrains Mono', ui-monospace, monospace",
          maxHeight: 80, overflowY: "auto",
        }}>
          <span style={{ color: "var(--text3)", fontSize: 9, fontWeight: 600 }}>CURRENT ACTIVITY:</span>
          <div style={{
            color: "var(--accent)", marginTop: 6, overflow: "hidden",
            textOverflow: "ellipsis", whiteSpace: "nowrap", lineHeight: 1.6,
          }}>
            {logs.length === 0 ? (
              <span style={{ color: "var(--text3)" }}>Preparing upload...</span>
            ) : (
              logs[logs.length - 1]
            )}
          </div>
        </div>

        {/* Logs */}
        <div style={{
          flex: 1, overflowY: "auto",
          background: "var(--surface2)", borderRadius: "var(--radius)", padding: 10,
          border: "1px solid var(--border)", fontSize: 9, fontFamily: "'JetBrains Mono', ui-monospace, monospace",
          maxHeight: 150,
        }}>
          {logs.length === 0 ? (
            <span style={{ color: "var(--text3)" }}>Preparing upload...</span>
          ) : (
            logs.map((log, i) => (
              <div key={i} style={{ marginBottom: 2, lineHeight: 1.4 }}>
                <span style={{ color: getLogColor(log) }}>{log}</span>
              </div>
            ))
          )}
          <div ref={logsEndRef} />
        </div>

        <button
          onClick={onCancel}
          style={{
            width: "100%", padding: "10px 0", fontSize: 12,
            ...btnStyle("secondary"),
            borderColor: "var(--red)", 
            color: "var(--red)",
            background: "rgba(217,103,79,0.06)",
            fontFamily: "inherit",
          }}
          onMouseEnter={e => {
            e.currentTarget.style.background = "rgba(217,103,79,0.15)";
            e.currentTarget.style.borderColor = "var(--red)";
          }}
          onMouseLeave={e => {
            e.currentTarget.style.background = "rgba(217,103,79,0.06)";
            e.currentTarget.style.borderColor = "var(--red)";
          }}
        >
          <X size={13} /> {tr("cancel_upload")}
        </button>
      </div>
    </div>
  );
}

function MainPanel({
  repo, tr, onPushComplete, onPushLog, onShowHelp, logs,
  localPath, onLocalPathChange, inlineRepoQuery, onInlineRepoQueryChange,
  onSelectRepo, onDetectFolder, detectedRepoSource, detectingRepo,
}: {
  repo: Repo | null;
  tr: (k: string) => string;
  onPushComplete: (result: PushResult) => void;
  onPushLog: (msg: string) => void;
  onShowHelp: () => void;
  logs: string[];
  localPath: string;
  onLocalPathChange: (path: string) => void;
  inlineRepoQuery: string;
  onInlineRepoQueryChange: (query: string) => void;
  onSelectRepo: (repo: Repo | null) => void;
  onDetectFolder: (path: string) => void;
  detectedRepoSource: string;
  detectingRepo: boolean;
}) {
  const [commitMsg, setCommitMsg] = useState("");
  const [inlineRepoResults, setInlineRepoResults] = useState<Repo[]>([]);
  const [inlineRepoLoading, setInlineRepoLoading] = useState(false);
  const inlineRepoAbortRef = useRef<AbortController | null>(null);
  const [cleanBefore, setCleanBefore] = useState(true);
  const [uploadMode, setUploadMode] = useState<"update" | "replace">("update");
  const [keepFiles, setKeepFiles] = useState("");
  const [keepQuery, setKeepQuery] = useState("");
  const [pushing, setPushing] = useState(false);
  const [showConfirm, setShowConfirm] = useState(false);

  useEffect(() => {
    const query = inlineRepoQuery.trim();
    if (!query) {
      inlineRepoAbortRef.current?.abort();
      setInlineRepoResults([]);
      setInlineRepoLoading(false);
      return;
    }
    const timer = window.setTimeout(async () => {
      inlineRepoAbortRef.current?.abort();
      const controller = new AbortController();
      inlineRepoAbortRef.current = controller;
      setInlineRepoLoading(true);
      try {
        const result = await API.listRepos({
          page: 1,
          per_page: 20,
          q: query,
          sort: "updated",
          direction: "desc",
          signal: controller.signal,
        });
        if (controller.signal.aborted) return;
        setInlineRepoResults(result.repos || []);
      } catch (error) {
        if ((error as DOMException)?.name === "AbortError" || controller.signal.aborted) return;
        console.error("Inline repository search failed:", error);
        setInlineRepoResults([]);
      } finally {
        if (!controller.signal.aborted) {
          setInlineRepoLoading(false);
        }
      }
    }, 250);
    return () => window.clearTimeout(timer);
  }, [inlineRepoQuery]);
  const [showForceConfirm, setShowForceConfirm] = useState(false);
  const [showCancelConfirm, setShowCancelConfirm] = useState(false);
  const [showDuplicateConfirm, setShowDuplicateConfirm] = useState(false);
  const [pushResult, setPushResult] = useState<PushResult | null>(null);
  const [hasPushed, setHasPushed] = useState(false);
  const [lastPushTime, setLastPushTime] = useState<Date | null>(null);
  const [showConfirmAgain, setShowConfirmAgain] = useState(false);
  const [isRePush, setIsRePush] = useState(false);
  const pushAbortControllerRef = useRef<AbortController | null>(null);
  const keepInputRef = useRef<HTMLInputElement>(null);
  const [isBrowsing, setIsBrowsing] = useState(false);


  const [scanResult, setScanResult] = useState<any>(null);
  const [scanLoading, setScanLoading] = useState(false);
  const [scanError, setScanError] = useState<string | null>(null);
  const [reScan, setReScan] = useState(false);
  const scanPathRef = useRef("");

  const [fileList, setFileList] = useState<ListedFile[]>([]);
  const fileListCacheRef = useRef<Map<string, ListedFile[]>>(new Map());
  const [suggestOpen, setSuggestOpen] = useState(false);
  const [suggestIdx, setSuggestIdx] = useState(-1);
  const [suggestLoading, setSuggestLoading] = useState(false);

  const [progressFiles, setProgressFiles] = useState<number>(0);
  const [progressCurrentFile, setProgressCurrentFile] = useState<string>("");
  const [pushProgress, setPushProgress] = useState<PushProgressState>({ percent: 0, message: "", phase: "" });
  const [animatedMessage, setAnimatedMessage] = useState("");
  const [dotCount, setDotCount] = useState(0);

  const keepList = useCallback(() => {
    return keepFiles.split(",").map(s => s.trim()).filter(Boolean);
  }, [keepFiles]);

  useEffect(() => {
    const unsubs: (() => void)[] = [];
    listen<any>("scan-progress", (event) => {
      setProgressFiles(event.payload.total_files);
      setProgressCurrentFile(event.payload.current_file);
    }).then(u => unsubs.push(u));

    listen<any>("push-progress", (event) => {
      const p = event.payload;
      setPushProgress({
        percent: p.percent ?? 0,
        message: p.message ?? "",
        phase: p.phase ?? "",
      });
    }).then(u => unsubs.push(u));

    listen<any>("push-log", (event) => {
      const { phase, message } = event.payload;
      onPushLog(formatPushLog(phase, message));
    }).then(u => unsubs.push(u));

    listen<any>("push-alert", (event) => {
      const { type, title, body } = event.payload;
      if (type === "force_push") {
        setShowForceConfirm(true);
        notify(title, body);
      } else if (type === "no_changes") {
        notify(title, body);
        onPushLog(`Warning: ${title} - ${body}`);
      }
    }).then(u => unsubs.push(u));

    return () => { unsubs.forEach(u => u()); };
  }, [onPushLog]);
useEffect(() => {
  if (!pushing) {
    setAnimatedMessage("");
    return;
  }
  const interval = setInterval(() => {
    setDotCount(prev => (prev + 1) % 4);
  }, 500);
  return () => clearInterval(interval);
}, [pushing]);


  useEffect(() => {
    const path = (localPath || "").trim();
    if (!path) {
      setScanResult(null);
      setScanError(null);
      setScanLoading(false);
      setReScan(false);
      scanPathRef.current = "";
      return;
    }

    const samePath = path === scanPathRef.current;
    scanPathRef.current = path;

    if (!samePath) {
      setScanResult(null);
      setScanError(null);
      setScanLoading(true);
    } else {
      setReScan(true);
    }

    const timer = setTimeout(async () => {
      try {
        setProgressFiles(0);
        setProgressCurrentFile("");
        const stats = await API.scanProject(path, keepList());
        setScanResult(stats);
        setScanError(null);
      } catch (e: any) {
        console.error("Scan failed:", e);
        setScanError(e.message || "Failed to analyze folder");
      } finally {
        setScanLoading(false);
        setReScan(false);
      }
    }, samePath ? 600 : 0);

    return () => clearTimeout(timer);
  }, [localPath, keepFiles, keepList]);

  useEffect(() => {
    const p = (localPath || "").trim();
    if (!p) {
      setFileList([]);
      return;
    }
    const cached = fileListCacheRef.current.get(p);
    if (cached) {
      setFileList(cached);
      return;
    }
    setSuggestLoading(true);
    const timer = setTimeout(async () => {
      try {
        const files = await API.listProjectFiles(p);
        fileListCacheRef.current.set(p, files);
        setFileList(files);
      } catch (e) {
        console.warn("listProjectFiles failed:", e);
      } finally {
        setSuggestLoading(false);
      }
    }, 400);
    return () => clearTimeout(timer);
  }, [localPath]);

  const suggestionList = useMemo(() => {
    if (!suggestOpen || !(localPath || "").trim()) return [];
    try {
      return rankSuggestions(keepQuery, fileList, toKeepSet(keepList()));
    } catch (e) {
      return [];
    }
  }, [suggestOpen, keepQuery, keepFiles, fileList, localPath, keepList]);

  const addKeepToken = (name: string) => {
    const tokens = keepList();
    const norm = tokens.map(t => t.toLowerCase());
    if (name && !norm.includes(name.toLowerCase())) {
      setKeepFiles(tokens.length ? [...tokens, name].join(", ") : name);
    }
    setKeepQuery("");
    setSuggestIdx(-1);
  };

  const removeKeepToken = (name: string) => {
    setKeepFiles(keepList().filter(t => t !== name).join(", "));
  };

const browsePath = async () => {
  if (isBrowsing) return; 
  setIsBrowsing(true);
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Project Folder"
    });
    if (selected && typeof selected === "string") {
      onLocalPathChange(selected);
      if (!repo) {
        onDetectFolder(selected);
      }
    }
  } catch (error) {
    console.error("Failed to open dialog:", error);
  } finally {
    setIsBrowsing(false);
  }
};


  const handlePush = async (force: boolean = false) => {
  if (!localPath) return;
  if (!repo) return;
  
  setShowConfirm(false);
  setShowForceConfirm(false);
  setShowConfirmAgain(false);
  
  if (isRePush && hasPushed) {
    setIsRePush(false);
    setShowDuplicateConfirm(false);
    await executePush(force);
    return;
  }
  
  if (hasPushed && !force) {
    setShowConfirmAgain(true);
    return;
  }
  
  setShowConfirm(true);
};

const executePush = async (force: boolean) => {
  if (!repo) {
    onPushLog("Error: No repository selected");
    setPushing(false);
    return;
  }
  
  setPushing(true);
  setPushResult(null);
  setPushProgress({ percent: 2, message: tr("pushing"), phase: "preparing" });
  onPushLog(`Preparing: Starting push to ${repo.full_name}...`);

  const controller = new AbortController();
  pushAbortControllerRef.current = controller;

  try {
    const secret = await invoke<string>("get_app_secret");
    const result = await API.pushProject({
      secret,
      repo_full_name: repo.full_name,
      local_path: localPath,
      commit_message: commitMsg || undefined,
      clean_before_push: true,
      is_private: repo.private,
      force_push: force,
      upload_mode: uploadMode,
      keep_files: keepList(),
      preview_secrets: scanResult?.secrets_found ?? 0,
      preview_lines_of_code: scanResult?.lines_of_code ?? 0,
      preview_total_size_mb: scanResult?.total_size_mb ?? 0,
      preview_clean_size_mb: scanResult?.clean_size_mb ?? 0,
    }, controller.signal);

    if (result.success) {
      setPushProgress({ percent: 100, message: tr("push_success"), phase: "done" });
      setPushResult(result);
      setPushing(false);
      onPushComplete(result);
      setShowDuplicateConfirm(true);
      setHasPushed(true);
      setLastPushTime(new Date());
    } else if (isForcePushError(result.error)) {
      setPushing(false);
      setShowForceConfirm(true);
      notify(tr("force_push_required"), tr("force_push_msg"));
    } else {
      onPushLog(`Error: ${result.error}`);
      setPushResult(result);
      setPushing(false);
      onPushComplete(result);
    }
  } catch (e: any) {
    if (e.name === "AbortError") {
      onPushLog(`Upload cancelled by user`);
      setPushResult({
        success: false, files_pushed: 0, files_cleaned: 0,
        secrets_blocked: 0, total_size_mb: 0, clean_size_mb: 0, lines_of_code: 0, commit_sha: null,
        error: "Upload cancelled",
      });
      setPushing(false);
    } else {
      const errMsg = e.message || "";
      if (isForcePushError(errMsg)) {
        setPushing(false);
        setShowForceConfirm(true);
        notify(tr("force_push_required"), tr("force_push_msg"));
      } else {
        onPushLog(`Error: ${e.message}`);
        setPushResult({
          success: false, files_pushed: 0, files_cleaned: 0,
          secrets_blocked: 0, total_size_mb: 0, clean_size_mb: 0, lines_of_code: 0, commit_sha: null,
          error: e.message,
        });
        setPushing(false);
        onPushComplete({
          success: false, files_pushed: 0, files_cleaned: 0,
          secrets_blocked: 0, total_size_mb: 0, clean_size_mb: 0, lines_of_code: 0, commit_sha: null,
          error: e.message,
        });
      }
    }
  } finally {
    pushAbortControllerRef.current = null;
  }
};



  const handleCancelPushConfirmed = async () => {
    setShowCancelConfirm(false);
    if (pushAbortControllerRef.current) {
      pushAbortControllerRef.current.abort();
    }
    if (repo) {
      try {
        await API.cancelPush();
      } catch (err) {
        console.error("Cancel API call failed:", err);
      }
    }
    setPushing(false);
  };

  const handleCancelPush = () => {
    setShowCancelConfirm(true);
  };

  if (!repo) {
    return (
      <div style={{
        flex: 1,
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        padding: 28,
        overflowY: "auto",
      }}>
        <div className="fade-in" style={{
          width: "100%",
          maxWidth: 520,
          background: "var(--surface)",
          border: "1px solid var(--border2)",
          borderRadius: 14,
          padding: 24,
          boxShadow: "0 18px 44px rgba(0,0,0,0.35)",
          display: "flex",
          flexDirection: "column",
          gap: 16,
        }}>
          <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
            <div style={{
              width: 40,
              height: 40,
              borderRadius: 10,
              background: "rgba(77,124,254,0.12)",
              border: "1px solid rgba(77,124,254,0.28)",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              flexShrink: 0,
            }}>
              <Github size={19} color="var(--accent)" />
            </div>
            <div style={{ minWidth: 0 }}>
              <h2 style={{ fontSize: 15, fontWeight: 700, color: "var(--text)", margin: 0 }}>
                {tr("no_repo_selected")}
              </h2>
              <p style={{ fontSize: 11, color: "var(--text2)", margin: "3px 0 0 0", lineHeight: 1.4 }}>
                {tf(tr, "select_or_search_repo", "Select or search for a repository to push your project")}
              </p>
            </div>
          </div>

          {localPath.trim() && (
            <div style={{
              display: "flex",
              alignItems: "center",
              gap: 10,
              padding: "10px 12px",
              borderRadius: 10,
              background: "rgba(63, 174, 132, 0.08)",
              border: "1px solid rgba(63, 174, 132, 0.25)",
            }}>
              <FolderOpen size={15} color="var(--accent3)" style={{ flexShrink: 0 }} />
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ fontSize: 9, fontWeight: 700, color: "var(--accent3)", textTransform: "uppercase", letterSpacing: "0.05em" }}>
                  {tf(tr, "detected_folder_label", "Selected folder")}
                </div>
                <div
                  title={localPath}
                  style={{
                    fontSize: 11,
                    color: "var(--text)",
                    fontFamily: "'JetBrains Mono', ui-monospace, monospace",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                    marginTop: 2,
                  }}
                >
                  {localPath}
                </div>
              </div>
              {detectingRepo && (
                <RefreshCw size={13} className="spinner" color="var(--accent)" style={{ flexShrink: 0 }} />
              )}
              <button
                onClick={() => onLocalPathChange("")}
                title={tr("clear_log")}
                style={{
                  background: "none",
                  border: "none",
                  color: "var(--text3)",
                  cursor: "pointer",
                  padding: 4,
                  display: "flex",
                  alignItems: "center",
                  flexShrink: 0,
                }}
              >
                <X size={13} />
              </button>
            </div>
          )}

          <div style={{ display: "flex", gap: 8, alignItems: "stretch" }}>
            <div style={{
              flex: 1,
              display: "flex",
              alignItems: "center",
              gap: 8,
              background: "var(--surface2)",
              border: "1px solid var(--border2)",
              borderRadius: 9,
              padding: "0 12px",
            }}>
              <Search size={14} color="var(--text3)" style={{ flexShrink: 0 }} />
              <input
                value={inlineRepoQuery}
                onChange={event => onInlineRepoQueryChange(event.target.value)}
                placeholder={tr("search_repos")}
                style={{
                  flex: 1,
                  background: "none",
                  border: "none",
                  outline: "none",
                  color: "var(--text)",
                  fontFamily: "inherit",
                  fontSize: 12,
                  padding: "10px 0",
                }}
              />
              {inlineRepoQuery && (
                <button
                  onClick={() => onInlineRepoQueryChange("")}
                  style={{
                    background: "none",
                    border: "none",
                    color: "var(--text3)",
                    cursor: "pointer",
                    padding: 2,
                    display: "flex",
                    alignItems: "center",
                  }}
                >
                  <X size={12} />
                </button>
              )}
            </div>
            <button
              onClick={browsePath}
              disabled={isBrowsing}
              style={{
                ...btnStyle("secondary"),
                display: "flex",
                alignItems: "center",
                gap: 6,
                whiteSpace: "nowrap",
                padding: "0 14px",
              }}
            >
              <FolderOpen size={14} color="var(--accent)" />
              {tf(tr, "browse_folder", "Browse Folder")}
            </button>
          </div>

          {inlineRepoLoading && (
            <div style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              gap: 8,
              padding: "14px 0",
              color: "var(--text2)",
              fontSize: 11,
            }}>
              <RefreshCw size={12} className="spinner" color="var(--accent)" />
              <span>{tr("loading_repos")}</span>
            </div>
          )}

          {!inlineRepoLoading && inlineRepoQuery.trim() && inlineRepoResults.length === 0 && (
            <div style={{
              padding: "16px 12px",
              textAlign: "center",
              borderRadius: 9,
              background: "var(--surface2)",
              border: "1px dashed var(--border)",
              fontSize: 11,
              color: "var(--text2)",
            }}>
              {tr("no_search_results").replace("{query}", inlineRepoQuery.trim())}
            </div>
          )}

          {!inlineRepoLoading && inlineRepoResults.length > 0 && (
            <div style={{
              maxHeight: 240,
              overflowY: "auto",
              display: "flex",
              flexDirection: "column",
              gap: 6,
              paddingRight: 2,
            }}>
              {inlineRepoResults.map(result => (
                <button
                  key={result.id}
                  className="inline-repo-card"
                  onClick={() => onSelectRepo(result)}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    {result.private
                      ? <Lock size={12} color="var(--yellow)" style={{ flexShrink: 0 }} />
                      : <Globe size={12} color="var(--accent3)" style={{ flexShrink: 0 }} />
                    }
                    <span style={{
                      fontSize: 12,
                      fontWeight: 600,
                      color: "var(--text)",
                      flex: 1,
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}>
                      {result.full_name}
                    </span>
                    <span style={{
                      fontSize: 9,
                      fontWeight: 600,
                      padding: "2px 6px",
                      borderRadius: 4,
                      background: result.private ? "rgba(217,164,65,0.12)" : "rgba(70,167,145,0.12)",
                      color: result.private ? "var(--yellow)" : "var(--accent3)",
                    }}>
                      {result.private ? tr("private") : tr("public")}
                    </span>
                    <ArrowRight size={12} color="var(--text3)" />
                  </div>
                  {result.description && (
                    <p style={{
                      margin: 0,
                      paddingLeft: 20,
                      fontSize: 10.5,
                      color: "var(--text2)",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}>
                      {result.description}
                    </p>
                  )}
                  <div style={{ display: "flex", alignItems: "center", gap: 12, paddingLeft: 20, fontSize: 10, color: "var(--text3)" }}>
                    {result.language && (
                      <span style={{
                        color: "var(--accent)",
                        background: "rgba(77,124,254,0.1)",
                        padding: "1px 6px",
                        borderRadius: 4,
                        fontWeight: 500,
                      }}>
                        {result.language}
                      </span>
                    )}
                    <span style={{ display: "flex", alignItems: "center", gap: 3 }}>
                      <Star size={10} />
                      {result.stargazers_count}
                    </span>
                    <span style={{ display: "flex", alignItems: "center", gap: 3 }}>
                      <Clock size={10} />
                      {new Date(result.updated_at).toLocaleDateString()}
                    </span>
                  </div>
                </button>
              ))}
            </div>
          )}

          {!inlineRepoQuery.trim() && (
            <div style={{
              fontSize: 11,
              color: "var(--text3)",
              textAlign: "center",
              paddingTop: 2,
            }}>
              {tr("detect_hint")}
            </div>
          )}
        </div>
      </div>
    );
  }

  return (
    <div style={{
      flex: 1, display: "flex", flexDirection: "column", overflow: "hidden",
    }}>
      <div style={{
        padding: "16px 20px 12px",
        borderBottom: "1px solid var(--border)",
        flexShrink: 0,
      }}>
        <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 6 }}>
          <div style={{
            width: 32, height: 32, borderRadius: "var(--radius)",
            background: "var(--surface2)",
            border: "1px solid var(--border2)",
            display: "flex", alignItems: "center", justifyContent: "center",
          }}>
            <FileCode size={14} color="var(--accent)" />
          </div>
          <div>
            <h2 style={{ fontSize: 14, fontWeight: 700, letterSpacing: "-0.2px" }}>
              {repo.name}
            </h2>
            <p style={{ fontSize: 10, color: "var(--text2)", margin: 0 }}>
              {repo.full_name}
            </p>
            {detectedRepoSource && (
              <div style={{ display: "flex", alignItems: "center", gap: 6, marginTop: 4 }}>
                <span style={{ fontSize: 9, color: "var(--green)" }}>
                  {tr("auto_detected").replace("{source}", detectedRepoSource)}
                </span>
                <button
                  onClick={() => onSelectRepo(null)}
                  style={{
                    border: "none",
                    background: "none",
                    color: "var(--accent)",
                    cursor: "pointer",
                    padding: 0,
                    fontFamily: "inherit",
                    fontSize: 9,
                  }}
                >
                  {tr("change_repo")}
                </button>
              </div>
            )}
          </div>
          <div style={{ marginLeft: "auto", display: "flex", gap: 6 }}>
            <Chip
              icon={repo.private ? <Lock size={9} /> : <Unlock size={9} />}
              label={repo.private ? tr("private") : tr("public")}
              color={repo.private ? "var(--yellow)" : "var(--accent3)"}
            />
            {repo.language && <Chip label={repo.language} color="var(--accent)" />}
            <Chip icon={<Star size={9} />} label={String(repo.stargazers_count)} color="var(--text2)" />
          </div>
        </div>
        {repo.description && (
          <p style={{ fontSize: 11, color: "var(--text2)", paddingLeft: 40, margin: 0 }}>
            {repo.description}
          </p>
        )}
      </div>

      <div style={{ flex: 1, overflowY: "auto", padding: "20px 24px", display: "flex", flexDirection: "column", maxWidth: 900, width: "100%", margin: "0 auto" }}>

        <div style={{
          background: "linear-gradient(135deg, rgba(77,124,254,0.06) 0%, rgba(70,167,145,0.03) 100%)",
          border: "1px solid rgba(77,124,254,0.15)",
          borderRadius: "var(--radius)",
          padding: "12px 16px",
          marginBottom: 16,
          display: "flex",
          alignItems: "center",
          gap: 12,
        }}>
          <div style={{
            background: "rgba(77,124,254,0.12)",
            borderRadius: 8,
            width: 32,
            height: 32,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            flexShrink: 0,
          }}>
            <HelpCircle size={16} color="var(--accent)" />
          </div>
          <div style={{ flex: 1 }}>
            <p style={{ fontSize: 11, fontWeight: 600, color: "var(--text)", margin: 0 }}>
              {tr("how_it_works_banner_title")}
            </p>
            <p style={{ fontSize: 10, color: "var(--text2)", margin: "2px 0 0 0", lineHeight: 1.4 }}>
              {tr("how_it_works_banner_desc")}
            </p>
          </div>
          <button
            onClick={onShowHelp}
            style={{
              background: "var(--surface3)",
              border: "1px solid var(--border2)",
              borderRadius: 6,
              padding: "4px 10px",
              fontSize: 10,
              fontWeight: 600,
              color: "var(--accent)",
              cursor: "pointer",
              whiteSpace: "nowrap",
              transition: "all 0.15s",
            }}
            onMouseEnter={e => {
              (e.currentTarget as HTMLElement).style.background = "var(--accent)";
              (e.currentTarget as HTMLElement).style.color = "#fff";
            }}
            onMouseLeave={e => {
              (e.currentTarget as HTMLElement).style.background = "var(--surface3)";
              (e.currentTarget as HTMLElement).style.color = "var(--accent)";
            }}
          >
            {tr("learn_more")}
          </button>
        </div>

        <Section label={tr("select_project")}>
          <div style={{ display: "flex", gap: 8 }}>
            <div style={{
              flex: 1,
              background: "var(--surface2)",
              border: "1px solid var(--border)",
              borderRadius: "var(--radius)",
              display: "flex", alignItems: "center", gap: 8,
              padding: "0 12px",
            }}>
              <FolderOpen size={12} color="var(--text3)" />
              <input
                value={localPath}
                onChange={e => onLocalPathChange(e.target.value)}
                placeholder={tr("no_project_selected")}
                style={{
                  background: "none", border: "none", outline: "none",
                  color: "var(--text)", fontSize: 12, width: "100%",
                  fontFamily: "'JetBrains Mono', ui-monospace, monospace", padding: "10px 0",
                }}
              />
            </div>
            <button onClick={browsePath} style={btnStyle("secondary")}>
              {tr("browse")}
            </button>
          </div>
          {scanLoading && (
            <div style={{
              background: "var(--surface2)",
              border: "1px solid var(--border)",
              borderRadius: "var(--radius)",
              padding: 14,
              textAlign: "center",
              color: "var(--text2)",
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              justifyContent: "center",
              gap: 8,
              fontSize: 11,
              marginTop: 10,
            }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <RefreshCw size={12} className="spinner" color="var(--accent)" />
                {tr("scan_preview_loading")}
              </div>
              {progressFiles > 0 && (
                <div style={{
                  fontSize: 10,
                  color: "var(--text3)",
                  marginTop: 4,
                  width: "100%",
                  textAlign: "center",
                }}>
                  <span style={{ fontWeight: 600, color: "var(--accent)" }}>{progressFiles}</span> files scanned...
                  {progressCurrentFile && (
                    <div style={{
                      fontFamily: "'JetBrains Mono', ui-monospace, monospace",
                      fontSize: 9,
                      color: "var(--text3)",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                      maxWidth: "100%",
                      marginTop: 4,
                      padding: "2px 8px",
                      background: "var(--surface3)",
                      borderRadius: 4,
                    }}>
                      {progressCurrentFile}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {scanError && (
            <div style={{
              background: "rgba(217,103,79,0.08)",
              border: "1px solid rgba(217,103,79,0.2)",
              borderRadius: "var(--radius)",
              padding: 10,
              color: "var(--red)",
              display: "flex",
              alignItems: "center",
              gap: 8,
              fontSize: 11,
              marginTop: 10,
            }}>
              <AlertCircle size={12} />
              {scanError}
            </div>
          )}

          {scanResult && (
            <div style={{
              background: "var(--surface2)",
              border: "1px solid var(--border)",
              borderRadius: "var(--radius)",
              padding: "12px 16px",
              marginTop: 10,
              display: "flex",
              flexDirection: "column",
              gap: 10,
            }}>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", borderBottom: "1px solid var(--border)", paddingBottom: 6 }}>
                <span style={{ fontSize: 11, fontWeight: 600, color: "var(--text)", display: "flex", alignItems: "center", gap: 6 }}>
                  {tr("scan_preview_title")}
                  {reScan && <RefreshCw size={10} className="spinner" color="var(--accent)" />}
                </span>
                <span style={{ fontSize: 9, color: "var(--accent)", background: "rgba(77,124,254,0.1)", padding: "2px 6px", borderRadius: 4, fontWeight: 500 }}>
                  {scanResult.lines_of_code ? scanResult.lines_of_code.toLocaleString() : 0} {tr("stats_badge_loc")}
                </span>
              </div>

              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                  <span style={{ fontSize: 9, color: "var(--text3)" }}>{tr("scan_preview_clean_files")}</span>
                  <span style={{ fontSize: 12, fontWeight: 600, color: "var(--text)" }}>
                    {scanResult.clean_files} <span style={{ fontSize: 8, fontWeight: 400, color: "var(--text3)" }}>/ {scanResult.total_files}</span>
                  </span>
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                  <span style={{ fontSize: 9, color: "var(--text3)" }}>{tr("scan_preview_clean_size")}</span>
                  <span style={{ fontSize: 12, fontWeight: 600, color: "var(--green)" }}>
                    {scanResult.clean_size_mb} {tr("stats_badge_size")} <span style={{ fontSize: 8, fontWeight: 400, color: "var(--text3)" }}>/ {scanResult.total_size_mb} {tr("stats_badge_size")}</span>
                  </span>
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                  <span style={{ fontSize: 9, color: "var(--text3)" }}>{tr("scan_preview_skipped_dirs")}</span>
                  <span style={{ fontSize: 12, fontWeight: 600, color: "var(--accent3)" }}>
                    {scanResult.skipped_dirs}
                  </span>
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                  <span style={{ fontSize: 9, color: "var(--text3)" }}>{tr("scan_preview_skipped_files")}</span>
                  <span style={{ fontSize: 12, fontWeight: 600, color: "var(--text2)" }}>
                    {scanResult.skipped_files}
                  </span>
                </div>
              </div>

              {scanResult.secrets_found > 0 && (
                <div style={{
                  background: "rgba(217,164,65,0.1)",
                  border: "1px solid rgba(217,164,65,0.2)",
                  borderRadius: 6,
                  padding: "6px 10px",
                  display: "flex",
                  alignItems: "center",
                  gap: 6,
                  color: "var(--yellow)",
                  fontSize: 10,
                  marginTop: 2,
                }}>
                  <Shield size={11} />
                  <span>
                    {scanResult.secrets_found} {tr("scan_preview_secrets")}
                  </span>
                </div>
              )}
            </div>
          )}
        </Section>

        <Section label={tr("commit_message")}>
          <input
            value={commitMsg}
            onChange={e => setCommitMsg(e.target.value)}
            placeholder={tr("commit_placeholder")}
            style={{
              width: "100%",
              background: "var(--surface2)",
              border: "1px solid var(--border)",
              borderRadius: "var(--radius)",
              padding: "10px 12px",
              color: "var(--text)",
              fontSize: 12,
              fontFamily: "inherit",
              outline: "none",
            }}
          />
        </Section>

        <Section label={tr("options_title") ?? "Options"}>
          <div style={{
            display: "flex", alignItems: "flex-start", gap: 10,
            padding: "12px 14px",
            background: "rgba(77,124,254,0.06)",
            border: "1px solid rgba(77,124,254,0.15)",
            borderRadius: "var(--radius)",
          }}>
            <div style={{
              width: 18, height: 18, borderRadius: "50%",
              background: "rgba(77,124,254,0.15)",
              display: "flex", alignItems: "center", justifyContent: "center",
              color: "var(--accent)", flexShrink: 0, marginTop: 1,
            }}>
              <Check size={11} color="var(--accent)" />
            </div>
            <div>
              <p style={{ fontSize: 12, fontWeight: 600, color: "var(--text)" }}>{tr("will_be_cleaned_title")}</p>
              <p style={{ fontSize: 11, color: "var(--text2)", marginTop: 2, lineHeight: 1.4 }}>
                {tr("will_be_cleaned_desc")}
              </p>
            </div>
          </div>

          <div style={{ marginTop: 12 }}>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 8 }}>
              <p style={{ fontSize: 12, fontWeight: 600, color: "var(--text)", margin: 0 }}>
                {tr("upload_mode_title")}
              </p>
              <span style={{
                fontSize: 9, textTransform: "uppercase", letterSpacing: "0.4px", fontWeight: 600,
                color: uploadMode === "update" ? "var(--accent3)" : "var(--red)",
                background: uploadMode === "update" ? "rgba(63,174,132,0.1)" : "rgba(217,103,79,0.1)",
                border: `1px solid ${uploadMode === "update" ? "rgba(63,174,132,0.3)" : "rgba(217,103,79,0.3)"}`,
                borderRadius: 20, padding: "3px 10px",
              }}>
                {tr(uploadMode === "update" ? "upload_mode_safe" : "upload_mode_destructive")}
              </span>
            </div>
            <div role="radiogroup" aria-label={tr("upload_mode_title")} style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
              {([["update", <RefreshCw size={14} key="i" />], ["replace", <Upload size={14} key="i" />]] as [string, React.ReactNode][]).map(([key, icon]) => {
                const active = uploadMode === key;
                return (
                  <button
                    key={key}
                    role="radio"
                    aria-checked={active}
                    onClick={() => setUploadMode(key as "update" | "replace")}
                    onMouseEnter={e => { if (!active) (e.currentTarget as HTMLElement).style.borderColor = "var(--border2)"; }}
                    onMouseLeave={e => { if (!active) (e.currentTarget as HTMLElement).style.borderColor = "var(--border)"; }}
                    style={{
                      position: "relative",
                      textAlign: "left",
                      cursor: "pointer",
                      background: active ? "rgba(77,124,254,0.08)" : "var(--surface2)",
                      border: `1.5px solid ${active ? "var(--accent)" : "var(--border)"}`,
                      borderRadius: "var(--radius)",
                      padding: "12px 14px",
                      transition: "border-color 0.15s, background 0.15s",
                      outline: "none",
                      display: "flex", flexDirection: "column", gap: 6,
                      fontFamily: "inherit",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 8, paddingRight: 20 }}>
                      <div style={{
                        width: 26, height: 26, borderRadius: 8, flexShrink: 0,
                        background: active ? "rgba(77,124,254,0.15)" : "var(--surface3)",
                        border: `1px solid ${active ? "rgba(77,124,254,0.4)" : "var(--border)"}`,
                        display: "flex", alignItems: "center", justifyContent: "center",
                        color: active ? "var(--accent)" : "var(--text3)",
                      }}>
                        {icon}
                      </div>
                      <span style={{ fontSize: 12, fontWeight: 700, color: "var(--text)" }}>
                        {tr(key === "update" ? "upload_mode_update" : "upload_mode_replace")}
                      </span>
                    </div>
                    <span style={{ fontSize: 10, color: "var(--text2)", lineHeight: 1.45 }}>
                      {tr(key === "update" ? "upload_mode_update_desc" : "upload_mode_replace_desc")}
                    </span>
                    <span style={{
                      position: "absolute", top: 12, right: 12,
                      width: 14, height: 14, borderRadius: "50%",
                      border: `1.5px solid ${active ? "var(--accent)" : "var(--border2)"}`,
                      background: active ? "var(--accent)" : "transparent",
                      display: "flex", alignItems: "center", justifyContent: "center",
                    }}>
                      {active && <Check size={9} color="#fff" strokeWidth={3.5} style={{ fontWeight: 900 }} />}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          <div style={{ marginTop: 12 }}>
            <p style={{ fontSize: 12, fontWeight: 600, color: "var(--text)", marginBottom: 2 }}>
              {tr("keep_files_title")}
            </p>
            <p style={{ fontSize: 10.5, color: "var(--text2)", marginBottom: 6, lineHeight: 1.4 }}>
              {tr("keep_files_desc")}
            </p>
            <div style={{ position: "relative" }}>
              <div
                onMouseDown={() => {
                  const el = keepInputRef.current;
                  if (el) { el.focus(); }
                }}
                style={{
                  background: "var(--surface2)",
                  border: suggestOpen ? "1px solid var(--accent)" : "1px solid var(--border)",
                  borderRadius: "var(--radius)",
                  padding: "5px 6px",
                  display: "flex", flexWrap: "wrap", alignItems: "center", gap: 4,
                  minHeight: 36, cursor: "text",
                  transition: "border-color 0.15s",
                }}
              >
                {keepList().map(token => (
                  <span key={token} style={{
                    display: "inline-flex", alignItems: "center", gap: 5,
                    background: "rgba(77,124,254,0.12)", border: "1px solid rgba(77,124,254,0.3)",
                    borderRadius: 6, padding: "2px 3px 2px 6px",
                  }}>
                    <FileTypeBadge name={token} />
                    <span style={{ fontSize: 10.5, fontWeight: 600, color: "var(--text)" }}>{token}</span>
                    <button
                      onMouseDown={e => { e.preventDefault(); removeKeepToken(token); }}
                      style={{
                        width: 14, height: 14, borderRadius: 4, border: "none", cursor: "pointer",
                        background: "rgba(255,255,255,0.08)", color: "var(--text2)",
                        display: "flex", alignItems: "center", justifyContent: "center",
                        padding: 0, margin: 0,
                      }}
                    >
                      <X size={9} strokeWidth={3} />
                    </button>
                  </span>
                ))}
                <input
                  ref={keepInputRef}
                  value={keepQuery}
                  onChange={e => setKeepQuery(e.target.value)}
                  onFocus={() => { setSuggestIdx(-1); setSuggestOpen(true); }}
                  onBlur={() => setTimeout(() => { setSuggestOpen(false); setSuggestIdx(-1); }, 120)}
                  onKeyDown={e => {
                    if (e.key === "Backspace" && !keepQuery && keepList().length > 0) {
                      removeKeepToken(keepList()[keepList().length - 1]);
                      return;
                    }
                    if (!suggestOpen || suggestionList.length === 0) {
                      if (e.key === "Escape") { setSuggestOpen(false); setSuggestIdx(-1); }
                      else if (e.key === "Enter" && keepQuery.trim()) {
                        e.preventDefault();
                        addKeepToken(keepQuery.trim());
                      }
                      return;
                    }
                    if (e.key === "ArrowDown") {
                      e.preventDefault();
                      setSuggestIdx(i => (i + 1) % suggestionList.length);
                    } else if (e.key === "ArrowUp") {
                      e.preventDefault();
                      setSuggestIdx(i => (i <= 0 ? suggestionList.length - 1 : i - 1));
                    } else if (e.key === "Enter" || e.key === "Tab") {
                      const s = suggestionList[suggestIdx];
                      if (s) {
                        e.preventDefault();
                        addKeepToken(s.name);
                      } else if (e.key === "Enter" && keepQuery.trim()) {
                        e.preventDefault();
                        addKeepToken(keepQuery.trim());
                      }
                    } else if (e.key === "Escape") {
                      setSuggestOpen(false);
                      setSuggestIdx(-1);
                    }
                  }}
                  placeholder={keepList().length === 0 ? tr("keep_files_placeholder") : ""}
                  style={{
                    flex: 1, minWidth: 150,
                    background: "none", border: "none", outline: "none",
                    color: "var(--text)", fontSize: 12,
                    padding: "5px 2px",
                  }}
                />
                {suggestLoading && (
                  <RefreshCw size={12} className="spinner" color="var(--text3)" style={{ margin: "0 4px" }} />
                )}
              </div>
              {suggestOpen && !suggestLoading && suggestionList.length > 0 && (
                <div className="fade-in" style={{
                  position: "absolute", top: "calc(100% + 4px)", left: 0, right: 0, zIndex: 60,
                  background: "var(--surface3)", border: "1px solid var(--border2)",
                  borderRadius: "var(--radius)", boxShadow: "0 12px 32px rgba(0,0,0,0.45)",
                  overflow: "hidden",
                }}>
                  <div style={{ maxHeight: 230, overflowY: "auto" }}>
                    {suggestionList.map((f, i) => (
                      <button
                        key={f.path + f.name}
                        onMouseDown={e => { e.preventDefault(); addKeepToken(f.name); }}
                        onMouseEnter={() => setSuggestIdx(i)}
                        style={{
                          width: "100%", display: "flex", alignItems: "center", gap: 8,
                          padding: "7px 10px", textAlign: "left", cursor: "pointer",
                          fontFamily: "inherit", border: "none",
                          borderBottom: "1px solid rgba(255,255,255,0.04)",
                          background: i === suggestIdx ? "rgba(77,124,254,0.12)" : "transparent",
                        }}
                      >
                        <FileTypeBadge name={f.name} />
                        <span style={{ fontSize: 11, color: "var(--text)", fontWeight: 600, flexShrink: 0 }}>
                          {f.name}
                        </span>
                        <span style={{
                          fontSize: 9, color: "var(--text3)", marginLeft: "auto",
                          overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", maxWidth: "46%",
                        }}>
                          {f.path}
                        </span>
                        <Check size={11} color="var(--accent)" style={{ flexShrink: 0 }} />
                      </button>
                    ))}
                  </div>
                </div>
              )}
              {suggestOpen && !suggestLoading && suggestionList.length === 0 && fileList.length > 0 && (
                <div style={{
                  position: "absolute", top: "calc(100% + 4px)", left: 0, right: 0, zIndex: 60,
                  background: "var(--surface3)", border: "1px solid var(--border2)", borderRadius: "var(--radius)",
                  padding: "8px 10px", fontSize: 10, color: "var(--text3)",
                }}>
                  {tr("keep_files_no_match")}
                </div>
              )}
            </div>
          </div>
        </Section>

        <div style={{ marginTop: 6, display: "flex", flexDirection: "column", gap: 8 }}>
         {pushing && (
  <div>
    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 6 }}>
      <span style={{ fontSize: 11, fontWeight: 600, color: "var(--text)" }}>{tr("upload_progress")}</span>
      <span style={{ fontSize: 11, fontWeight: 700, color: "var(--accent)", fontFamily: "'JetBrains Mono', ui-monospace, monospace" }}>
        {pushProgress.percent}%
      </span>
    </div>
    {pushProgress.message && (
      <p style={{ fontSize: 9, color: "var(--text3)", margin: "0 0 6px 0", fontFamily: "'JetBrains Mono', ui-monospace, monospace" }}>
        {animatedMessage || pushProgress.message}
      </p>
    )}
    <div style={{
      width: "100%", height: 8, background: "var(--surface2)",
      borderRadius: "var(--radius)", overflow: "hidden", border: "1px solid var(--border)",
      boxShadow: "inset 0 1px 3px rgba(0,0,0,0.2)",
    }}>
      <div style={{
        height: "100%",
        background: "var(--accent)",
        width: `${Math.max(pushProgress.percent, 3)}%`,
        transition: "width 0.3s ease-out",
      }} />
    </div>
  </div>
)}

          <div style={{ display: "flex", gap: 12, marginTop: 8 }}>
  <button
  onClick={() => {
    if (!localPath) {
      notify("Warning", "Please select a project folder first");
      return;
    }
    if (pushing) return;
    if (hasPushed) {
      setShowConfirmAgain(true);
    } else {
      setShowConfirm(true);
    }
  }}
  disabled={!localPath || pushing}
  style={{
    ...btnStyle("primary"),
    flex: 2,
    padding: pushing ? "10px 0" : "12px 0",
    fontSize: pushing ? 12 : 13,
    fontWeight: 600,
    opacity: !localPath ? 0.5 : 1,
    cursor: !localPath ? "not-allowed" : "pointer",
  }}
>
  {pushing ? (
    <><RefreshCw size={13} className="spinner" /> {tr("pushing")}</>
  ) : hasPushed ? (
    <><Upload size={14} /> {tr("push_again")}</>
  ) : (
    <><Upload size={14} /> {tr("push_update")}</>
  )}
</button>

  {pushing && (
    <button
      onClick={handleCancelPush}
      style={{
        ...btnStyle("secondary"),
        flex: 1,
        padding: "10px 0",
        borderColor: "var(--red)",
        color: "var(--red)",
      }}
    >
      <X size={13} /> {tr("cancel_upload")}
    </button>
  )}

  {hasPushed && !pushing && (
    <button
      onClick={() => {
        setHasPushed(false);
        onLocalPathChange("");
        setCommitMsg("");
        setScanResult(null);
        setPushResult(null);
        setPushProgress({ percent: 0, message: "", phase: "" });
      }}
      style={{
        ...btnStyle("secondary"),
        flex: 1,
        padding: "10px 0",
        background: "var(--surface3)",
        borderColor: "var(--accent3)",
        color: "var(--accent3)",
      }}
      onMouseEnter={e => {
        e.currentTarget.style.background = "var(--surface2)";
        e.currentTarget.style.borderColor = "var(--accent)";
        e.currentTarget.style.color = "var(--accent)";
      }}
      onMouseLeave={e => {
        e.currentTarget.style.background = "var(--surface3)";
        e.currentTarget.style.borderColor = "var(--accent3)";
        e.currentTarget.style.color = "var(--accent3)";
      }}
    >
      <RefreshCw size={13} /> {tr("new_push")}
    </button>
  )}
</div>
          {!localPath && !pushing && (
            <div style={{
              fontSize: 10,
              color: "var(--yellow)",
              marginTop: 8,
              display: "flex",
              alignItems: "center",
              gap: 6,
              padding: "6px 10px",
              background: "rgba(217,164,65,0.1)",
              borderRadius: "var(--radius)",
            }}>
              <AlertCircle size={10} />
              <span>{tr("please_select_folder")}</span>
            </div>
          )}
        </div>
      </div>

      {showConfirm && (
        <Modal onClose={() => setShowConfirm(false)}>
          <div style={{ textAlign: "center", padding: "8px 0" }}>
            <div style={{
              width: 48, height: 48, borderRadius: "50%",
              background: "rgba(77,124,254,0.15)",
              display: "flex", alignItems: "center", justifyContent: "center",
              margin: "0 auto 16px",
            }}>
              <Upload size={20} color="var(--accent)" />
            </div>
            <h3 style={{ fontSize: 16, fontWeight: 700, marginBottom: 8 }}>
              {tr("confirm_push")} {repo.name}
            </h3>
            <p style={{ fontSize: 12, color: "var(--text2)", marginBottom: 16 }}>
              {tr("confirm_push_msg")}
            </p>
            <div style={{
              fontSize: 11, background: "var(--surface2)",
              border: "1px solid var(--border)", borderRadius: "var(--radius)",
              padding: "8px 10px", marginBottom: 24, display: "flex",
              alignItems: "center", justifyContent: "space-between",
            }}>
              <span style={{ color: "var(--text2)" }}>{tr("upload_mode_title")}</span>
              <span style={{ color: "var(--accent)", fontWeight: 700 }}>
                {uploadMode === "update" ? tr("upload_mode_update") : tr("upload_mode_replace")}
              </span>
            </div>
            <div style={{ display: "flex", gap: 10 }}>
              <button
                onClick={() => setShowConfirm(false)}
                style={{ ...btnStyle("secondary"), flex: 1, padding: "10px 0" }}
              >
                {tr("cancel")}
              </button>
<button
  onClick={() => {
    setShowConfirm(false);
    executePush(false);
  }}
  style={{ ...btnStyle("primary"), flex: 1, padding: "10px 0" }}
>
  {tr("confirm")}
</button>
            </div>
          </div>
        </Modal>
      )}

      {showCancelConfirm && (
        <Modal onClose={() => setShowCancelConfirm(false)}>
          <div style={{ textAlign: "center", padding: "8px 0" }}>
            <div style={{
              width: 48, height: 48, borderRadius: "50%",
              background: "rgba(217,103,79,0.15)",
              display: "flex", alignItems: "center", justifyContent: "center",
              margin: "0 auto 16px",
            }}>
              <AlertCircle size={20} color="var(--red)" />
            </div>
            <h3 style={{ fontSize: 16, fontWeight: 700, marginBottom: 8 }}>
              {tr("cancel_upload_confirm")}
            </h3>
            <p style={{ fontSize: 12, color: "var(--text2)", marginBottom: 24 }}>
              {tr("cancel_upload_msg")}
            </p>
            <div style={{ display: "flex", gap: 10 }}>
              <button
                onClick={() => setShowCancelConfirm(false)}
                style={{ ...btnStyle("secondary"), flex: 1, padding: "10px 0" }}
              >
                {tr("cancel")}
              </button>
              <button
                onClick={handleCancelPushConfirmed}
                style={{
                  ...btnStyle("primary"),
                  background: "var(--red)",
                  borderColor: "var(--red)",
                  color: "#fff",
                  flex: 1,
                  padding: "10px 0"
                }}
                onMouseEnter={e => {
                  e.currentTarget.style.background = "#ff7675";
                  e.currentTarget.style.borderColor = "#ff7675";
                }}
                onMouseLeave={e => {
                  e.currentTarget.style.background = "var(--red)";
                  e.currentTarget.style.borderColor = "var(--red)";
                }}
              >
                {tr("cancel_upload_yes")}
              </button>
            </div>
          </div>
        </Modal>
      )}

      {showForceConfirm && (
        <Modal onClose={() => setShowForceConfirm(false)}>
          <div style={{ textAlign: "center", padding: "8px 0" }}>
            <div style={{
              width: 48, height: 48, borderRadius: "50%",
              background: "rgba(217,103,79,0.15)",
              display: "flex", alignItems: "center", justifyContent: "center",
              margin: "0 auto 16px",
            }}>
              <AlertCircle size={20} color="var(--red)" strokeWidth={2} />
            </div>
            <h3 style={{ fontSize: 16, fontWeight: 700, marginBottom: 8, color: "var(--red)" }}>
              {tr("force_push_required")}
            </h3>
            <p style={{ fontSize: 12, color: "var(--text2)", marginBottom: 24, lineHeight: 1.4 }}>
              {tr("force_push_msg")}
            </p>
            <div style={{ display: "flex", gap: 10 }}>
              <button
                onClick={() => setShowForceConfirm(false)}
                style={{ ...btnStyle("secondary"), flex: 1, padding: "10px 0" }}
              >
                {tr("cancel")}
              </button>
              <button
                onClick={() => {
                  setShowForceConfirm(false);
                  executePush(true);
                }}
                style={{
                  ...btnStyle("primary"),
                  background: "var(--red)",
                  borderColor: "var(--red)",
                  color: "#fff",
                  flex: 1,
                  padding: "10px 0"
                }}
                onMouseEnter={e => {
                  e.currentTarget.style.background = "#ff7675";
                  e.currentTarget.style.borderColor = "#ff7675";
                }}
                onMouseLeave={e => {
                  e.currentTarget.style.background = "var(--red)";
                  e.currentTarget.style.borderColor = "var(--red)";
                }}
              >
                {tr("force_push_btn")}
              </button>
            </div>
          </div>
        </Modal>
      )}
      {showConfirmAgain && (
  <Modal onClose={() => setShowConfirmAgain(false)}>
    <div style={{ textAlign: "center", padding: "8px 0" }}>
      <div style={{
        width: 48, height: 48, borderRadius: "50%",
        background: "rgba(217,164,65,0.15)",
        display: "flex", alignItems: "center", justifyContent: "center",
        margin: "0 auto 16px",
      }}>
        <AlertCircle size={20} color="var(--yellow)" />
      </div>
      <h3 style={{ fontSize: 16, fontWeight: 700, marginBottom: 8, color: "var(--yellow)" }}>
        {tr("push_again_warning_title")}
      </h3>
      <p style={{ fontSize: 12, color: "var(--text2)", marginBottom: 24, lineHeight: 1.4 }}>
        {tr("push_again_warning_msg").replace("{minutes}", String(lastPushTime ? Math.floor((Date.now() - lastPushTime.getTime()) / 60000) : 0))}
      </p>
      <div style={{ display: "flex", gap: 10 }}>
        <button
          onClick={() => setShowConfirmAgain(false)}
          style={{ ...btnStyle("secondary"), flex: 1, padding: "10px 0" }}
        >
          {tr("cancel")}
        </button>
        <button
          onClick={() => {
            setShowConfirmAgain(false);
            setShowConfirm(true);
          }}
          style={{ ...btnStyle("primary"), flex: 1, padding: "10px 0", background: "var(--accent)", borderColor: "var(--accent)" }}
        >
          <Upload size={12} /> {tr("push_again")}
        </button>
      </div>
    </div>
  </Modal>
)}


       {showDuplicateConfirm && (
  <Modal onClose={() => setShowDuplicateConfirm(false)}>
    <div style={{ textAlign: "center", padding: "8px 0" }}>
      
      <div style={{
        background: "linear-gradient(135deg, rgba(63,174,132,0.1) 0%, rgba(77,124,254,0.05) 100%)",
        border: "1px solid rgba(63,174,132,0.3)",
        borderRadius: "var(--radius-lg)",
        padding: "20px",
        marginBottom: 24,
        textAlign: "center",
      }}>
        <div style={{
          width: 48,
          height: 48,
          borderRadius: "50%",
          background: "rgba(63,174,132,0.15)",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          margin: "0 auto 12px",
        }}>
          <Check size={24} color="var(--green)" strokeWidth={2.5} />
        </div>
        <p style={{
          fontSize: 14,
          fontWeight: 700,
          color: "var(--green)",
          marginBottom: 8,
        }}>
          {tr("push_success")}
        </p>
        <p style={{
          fontSize: 12,
          color: "var(--text2)",
          marginBottom: 16,
        }}>
          {tr("push_success_message")}
        </p>
        <div style={{
          padding: "10px 16px",
          background: "rgba(77,124,254,0.12)",
          borderRadius: "var(--radius)",
          display: "inline-flex",
          alignItems: "center",
          gap: 10,
        }}>
          <Github size={16} color="var(--accent)" />
          <a
            href={repo?.html_url}
            target="_blank"
            rel="noopener noreferrer"
            style={{
              color: "var(--accent)",
              textDecoration: "none",
              fontSize: 12,
              fontWeight: 500,
            }}
            onMouseEnter={e => {
              e.currentTarget.style.textDecoration = "underline";
            }}
            onMouseLeave={e => {
              e.currentTarget.style.textDecoration = "none";
            }}
          >
            {repo?.full_name}
          </a>
        </div>
      </div>
      
      {pushResult && (
        <div style={{
          background: "var(--surface2)", 
          borderRadius: "var(--radius-lg)", 
          padding: "14px 16px",
          marginBottom: 24, 
          fontSize: 12, 
          textAlign: "left",
          border: "1px solid var(--border)"
        }}>
          <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 10 }}>
            <span style={{ color: "var(--text3)" }}>Files pushed:</span>
            <span style={{ color: "var(--accent)", fontWeight: 600 }}>{pushResult.files_pushed}</span>
          </div>
          <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 10 }}>
            <span style={{ color: "var(--text3)" }}>Files cleaned:</span>
            <span style={{ color: "var(--green)", fontWeight: 600 }}>{pushResult.files_cleaned}</span>
          </div>
          <div style={{ display: "flex", justifyContent: "space-between" }}>
            <span style={{ color: "var(--text3)" }}>Size saved:</span>
            <span style={{ color: "var(--green)", fontWeight: 600 }}>{(pushResult.total_size_mb - pushResult.clean_size_mb)} MB</span>
          </div>
        </div>
      )}
      
      <div style={{ display: "flex", gap: 12 }}>
        <button
         onClick={() => {
          console.log("Opening URL:", repo?.html_url);
         if (repo?.html_url) {
         shellOpen(repo.html_url);
              } else {
                 notify("Error", "Repository URL not found");
             }
          }}
          style={{ 
            ...btnStyle("primary"), 
            flex: 1, 
            padding: "12px 0",
            background: "var(--accent)",
            borderColor: "var(--accent)",
            fontSize: 13,
            fontWeight: 600,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            gap: 8,
          }}
        >
          <Github size={16} /> {tr("open_repo_github")}
        </button>
        <button
          onClick={() => {
            setShowDuplicateConfirm(false);
            setIsRePush(true);
            executePush(false);
          }}
          style={{ 
            ...btnStyle("primary"), 
            flex: 1, 
            padding: "12px 0", 
            background: "var(--green)", 
            borderColor: "var(--green)",
            fontSize: 13,
            fontWeight: 600,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            gap: 8,
          }}
        >
          <Upload size={16} /> {tr("push_again")}
        </button>
      </div>
    </div>
  </Modal>
)}

    </div>
  );
}

function LogPanel({ logs, history, visible, onClear, onToggle, tr }: {
  logs: string[];
  history: PushRecord[];
  visible: boolean;
  onClear: () => void;
  onToggle: () => void;
  tr: (k: string) => string;
}) {
  const [tab, setTab] = useState<"log" | "history">("log");
  const logRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (logRef.current) logRef.current.scrollTop = logRef.current.scrollHeight;
  }, [logs]);

  return (
    <div style={{
      width: visible ? 280 : 40,
      flexShrink: 0,
      background: "var(--sidebar)",
      borderLeft: "1px solid var(--border)",
      position: "relative",
      overflow: "hidden",
      transition: "width 0.28s cubic-bezier(0.22, 1, 0.36, 1)",
    }}>
      <button
        type="button"
        className="log-panel-rail"
        onClick={onToggle}
        title={tr("show_log")}
        aria-label={tr("show_log")}
        style={{
          opacity: visible ? 0 : 1,
          pointerEvents: visible ? "none" : "auto",
        }}
      >
        <div className="log-rail-icon-wrap">
          <PanelRightOpen size={13} />
          <ChevronLeft size={9} style={{ marginLeft: -2 }} />
        </div>
        <span style={{
          writingMode: "vertical-rl",
          transform: "rotate(180deg)",
          fontSize: 10,
          fontWeight: 600,
          letterSpacing: "0.08em",
          textTransform: "uppercase",
          whiteSpace: "nowrap",
        }}>
          {tr("activity_log")}
        </span>
        {logs.length > 0 && (
          <span style={{
            fontSize: 9,
            fontWeight: 700,
            padding: "2px 6px",
            borderRadius: 999,
            background: "rgba(77, 124, 254, 0.16)",
            border: "1px solid rgba(77, 124, 254, 0.35)",
            color: "var(--accent)",
            lineHeight: 1.2,
          }}>
            {logs.length > 99 ? "99+" : logs.length}
          </span>
        )}
      </button>

      <div style={{
        position: "absolute",
        top: 0,
        left: 0,
        bottom: 0,
        width: 280,
        display: "flex",
        flexDirection: "column",
        opacity: visible ? 1 : 0,
        transform: visible ? "translateX(0)" : "translateX(14px)",
        pointerEvents: visible ? "auto" : "none",
        transition: "opacity 0.2s ease, transform 0.28s cubic-bezier(0.22, 1, 0.36, 1)",
      }}>
        <div style={{
          display: "flex",
          alignItems: "center",
          borderBottom: "1px solid var(--border)",
          padding: "0 8px 0 10px",
        }}>
          {[
            { id: "log",     label: tr("activity_log"), icon: <Zap size={10} /> },
            { id: "history", label: tr("recent_pushes"), icon: <History size={10} /> },
          ].map(tb => (
            <button
              key={tb.id}
              onClick={() => setTab(tb.id as "log" | "history")}
              style={{
                padding: "8px 10px",
                background: "none", border: "none",
                borderBottom: `2px solid ${tab === tb.id ? "var(--accent)" : "transparent"}`,
                color: tab === tb.id ? "var(--text)" : "var(--text3)",
                cursor: "pointer",
                display: "flex", alignItems: "center", gap: 4,
                fontSize: 10, fontWeight: 500,
                transition: "all 0.2s cubic-bezier(0.4, 0, 0.2, 1)",
                fontFamily: "inherit",
              }}
            >
              {tb.icon} {tb.label}
            </button>
          ))}
          <div style={{ flex: 1 }} />
          {tab === "log" && (
            <button
              onClick={onClear}
              title={tr("clear_log")}
              style={{
                padding: "8px 6px",
                background: "none", border: "none",
                color: "var(--text3)", cursor: "pointer",
                display: "flex", alignItems: "center",
              }}
            >
              <Trash2 size={11} />
            </button>
          )}
          <button
            type="button"
            className="log-collapse-btn"
            onClick={onToggle}
            title={tr("hide_log")}
            aria-label={tr("hide_log")}
          >
            <PanelRightClose size={13} />
            <ChevronRight size={10} style={{ marginLeft: -2 }} />
          </button>
        </div>

        <div style={{
          flex: 1, 
          position: "relative",
          overflow: "hidden",
        }}>
          <div
            ref={logRef}
            style={{
              position: "absolute",
              left: tab === "log" ? 0 : "-100%",
              width: "100%",
              height: "100%",
              overflowY: "auto",
              padding: 10,
              fontFamily: "'JetBrains Mono', ui-monospace, monospace", 
              fontSize: 10,
              transition: "left 0.3s cubic-bezier(0.4, 0, 0.2, 1)",
            }}
          >
            {logs.length === 0 ? (
              <p style={{ color: "var(--text3)", textAlign: "center", marginTop: 24, fontSize: 11 }}>
                {tr("no_activity")}
              </p>
            ) : logs.map((log, i) => (
              <div key={i} style={{ marginBottom: 2, lineHeight: 1.4 }}>
                <span style={{ color: getLogColor(log) }}>{log}</span>
              </div>
            ))}
          </div>

          <div 
            style={{ 
              position: "absolute",
              left: tab === "history" ? 0 : "100%",
              width: "100%",
              height: "100%",
              overflowY: "auto", 
              padding: 6,
              transition: "left 0.3s cubic-bezier(0.4, 0, 0.2, 1)",
            }}>
            {history.length === 0 ? (
              <p style={{ color: "var(--text3)", textAlign: "center", marginTop: 24, fontSize: 11 }}>
                {tr("no_history")}
              </p>
            ) : history.map(record => (
              <div key={record.id} style={{
                padding: "10px 12px",
                background: "var(--surface2)",
                border: "1px solid var(--border)",
                borderRadius: "var(--radius)",
                marginBottom: 6,
                display: "flex",
                flexDirection: "column",
                gap: 4,
              }}>
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                  <a
                    href={record.repo_url}
                    target="_blank"
                    rel="noopener noreferrer"
                    style={{
                      fontSize: 10, fontWeight: 700, color: "var(--accent)",
                      textDecoration: "none", overflow: "hidden", textOverflow: "ellipsis",
                      whiteSpace: "nowrap", flex: 1, marginRight: 6,
                    }}
                  >
                    {record.repo_name.split("/")[1] ?? record.repo_name}
                  </a>
                  <span style={{
                    fontSize: 7, fontWeight: 600, padding: "1px 4px", borderRadius: 3,
                    background: record.is_private ? "rgba(217,164,65,0.15)" : "rgba(77,124,254,0.15)",
                    color: record.is_private ? "var(--yellow)" : "var(--accent)",
                  }}>
                    {record.is_private ? tr("private") : tr("public")}
                  </span>
                </div>

                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "4px 8px", borderTop: "1px dashed var(--border)", borderBottom: "1px dashed var(--border)", padding: "4px 0" }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 3, fontSize: 9, color: "var(--text2)" }}>
                    <Upload size={8} color="var(--accent)" />
                    <span>{record.files_pushed} {tr("files")}</span>
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: 3, fontSize: 9, color: "var(--text2)" }}>
                    <Trash2 size={8} color="var(--accent3)" />
                    <span>{record.files_cleaned} {tr("files_cleaned").split(" ")[0]}</span>
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: 3, fontSize: 9, color: "var(--text2)" }}>
                    <FileCode size={8} color="var(--text3)" />
                    <span>{record.lines_of_code ? record.lines_of_code.toLocaleString() : 0} {tr("stats_badge_loc")}</span>
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: 3, fontSize: 9, color: "var(--text2)" }}>
                    <Clock size={8} color="var(--green)" />
                    <span>{record.total_size_mb}MB → {record.clean_size_mb}MB</span>
                  </div>
                </div>

                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", fontSize: 8, color: "var(--text3)" }}>
                  <span>{new Date(record.created_at).toLocaleDateString()}</span>
                  {record.secrets_blocked > 0 && (
                    <span style={{ display: "flex", alignItems: "center", gap: 2, color: "var(--yellow)", fontWeight: 600 }}>
                      <Shield size={8} />
                      {record.secrets_blocked} Blocked
                    </span>
                  )}
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

function Section({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div style={{ marginBottom: 16 }}>
      <p style={{ fontSize: 11, color: "var(--text3)", fontWeight: 600, marginBottom: 6, textTransform: "uppercase", letterSpacing: "0.5px" }}>
        {label}
      </p>
      {children}
    </div>
  );
}

function Chip({ icon, label, color }: { icon?: React.ReactNode; label: string; color: string }) {
  return (
    <div style={{
      display: "flex", alignItems: "center", gap: 4,
      padding: "3px 8px", borderRadius: 5,
      background: `${color}15`,
      border: `1px solid ${color}30`,
      color,
      fontSize: 10, fontWeight: 500,
    }}>
      {icon}{label}
    </div>
  );
}

const FILE_BADGE_STYLES: Record<string, { label: string; bg: string; fg: string }> = {
  ts:     { label: "TS",   bg: "#3178c6", fg: "#fff" },
  tsx:    { label: "TSX",  bg: "#3178c6", fg: "#fff" },
  js:     { label: "JS",   bg: "#f0d264", fg: "#191909" },
  jsx:    { label: "JSX",  bg: "#f0d264", fg: "#191909" },
  mjs:    { label: "JS",   bg: "#f0d264", fg: "#191909" },
  cjs:    { label: "JS",   bg: "#f0d264", fg: "#191909" },
  json:   { label: "{}",   bg: "#c9b458", fg: "#191909" },
  jsonc:  { label: "{}",   bg: "#c9b458", fg: "#191909" },
  css:    { label: "#",    bg: "#7d5fb8", fg: "#fff" },
  scss:   { label: "SCS",  bg: "#c6538c", fg: "#fff" },
  less:   { label: "LES",  bg: "#2a78b5", fg: "#fff" },
  html:   { label: "<>",   bg: "#e44d26", fg: "#fff" },
  vue:    { label: "VUE",  bg: "#41b883", fg: "#08261b" },
  svelte: { label: "SVE",  bg: "#ff3e00", fg: "#fff" },
  md:     { label: "MD",   bg: "#47505c", fg: "#fff" },
  py:     { label: "PY",   bg: "#3776ab", fg: "#fff" },
  rs:     { label: "RS",   bg: "#dea584", fg: "#3a1f16" },
  go:     { label: "GO",   bg: "#00add8", fg: "#0b1f26" },
  java:   { label: "JV",   bg: "#e76f00", fg: "#fff" },
  rb:     { label: "RB",   bg: "#cc342d", fg: "#fff" },
  php:    { label: "PHP",  bg: "#777bb3", fg: "#fff" },
  yml:    { label: "YM",   bg: "#5b8db8", fg: "#fff" },
  yaml:   { label: "YA",   bg: "#5b8db8", fg: "#fff" },
  toml:   { label: "TM",   bg: "#9f9f9f", fg: "#1a1a1a" },
  lock:   { label: "LN",   bg: "#4c8a5b", fg: "#fff" },
  env:    { label: "KV",   bg: "#8a5a2b", fg: "#fff" },
  svg:    { label: "SVG",  bg: "#e7a152", fg: "#241202" },
  png:    { label: "IM",   bg: "#3aa160", fg: "#fff" },
  jpg:    { label: "IM",   bg: "#3aa160", fg: "#fff" },
  jpeg:   { label: "IM",   bg: "#3aa160", fg: "#fff" },
  gif:    { label: "IM",   bg: "#3aa160", fg: "#fff" },
  webp:   { label: "IM",   bg: "#3aa160", fg: "#fff" },
  ico:    { label: "ICO",  bg: "#5b8db8", fg: "#fff" },
  txt:    { label: "TXT",  bg: "#5a6472", fg: "#fff" },
  sql:    { label: "SQL",  bg: "#db7c2b", fg: "#fff" },
  sh:     { label: "SH",   bg: "#3e819f", fg: "#fff" },
  bat:    { label: "BAT",  bg: "#3e2330", fg: "#fff" },
  ps1:    { label: "PS1",  bg: "#375182", fg: "#fff" },
};

function FileTypeBadge({ name }: { name: string }) {
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
  const style = FILE_BADGE_STYLES[ext] ?? {
    label: (ext || "F").slice(0, 3).toUpperCase(),
    bg: "#47505c",
    fg: "#fff",
  };
  return (
    <div style={{
      width: 20, height: 20, borderRadius: 5, flexShrink: 0,
      background: style.bg, color: style.fg,
      display: "flex", alignItems: "center", justifyContent: "center",
      fontSize: 7.5, fontWeight: 800, letterSpacing: "-0.4px",
      fontFamily: "'JetBrains Mono', ui-monospace, monospace",
    }}>
      {style.label}
    </div>
  );
}

function StatBadge({ icon, val, color }: { icon: React.ReactNode; val: number; color: string }) {
  return (
    <span style={{
      display: "inline-flex", alignItems: "center", gap: 3,
      fontSize: 10, color, fontFamily: "'JetBrains Mono', ui-monospace, monospace",
    }}>
      {icon}{val}
    </span>
  );
}

function Modal({ children, onClose }: { children: React.ReactNode; onClose: () => void }) {
  return (
    <div
      onClick={onClose}
      style={{
        position: "fixed", top: 40, left: 0, right: 0, bottom: 0, background: "rgba(0,0,0,0.7)",
        display: "flex", alignItems: "center", justifyContent: "center", zIndex: 200,
      }}
    >
      <div
        onClick={e => e.stopPropagation()}
        className="fade-in"
        style={{
          background: "var(--surface)",
          border: "1px solid var(--border2)",
          borderRadius: "var(--radius-lg)",
          padding: "24px 28px",
          width: 380,
          position: "relative",
        }}
      >
        <button
          onClick={onClose}
          style={{
            position: "absolute",
            top: 12,
            right: 12,
            background: "none",
            border: "none",
            color: "var(--text3)",
            cursor: "pointer",
            padding: 4,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            borderRadius: 4,
          }}
          onMouseEnter={e => {
            e.currentTarget.style.background = "var(--surface2)";
            e.currentTarget.style.color = "var(--text)";
          }}
          onMouseLeave={e => {
            e.currentTarget.style.background = "transparent";
            e.currentTarget.style.color = "var(--text3)";
          }}
        >
          <X size={14} />
        </button>
        {children}
      </div>
    </div>
  );
}

function var_(v: string) { return `var(${v})`; }

function btnStyle(variant: "primary" | "secondary") {
  return {
    display: "inline-flex", alignItems: "center", justifyContent: "center", gap: 6,
    padding: "8px 14px",
    background: variant === "primary" ? "var(--accent)" : "var(--surface2)",
    border: `1px solid ${variant === "primary" ? "var(--accent)" : "var(--border)"}`,
    borderRadius: "var(--radius)",
    color: variant === "primary" ? "#fff" : "var(--text)",
    fontSize: 12, fontWeight: 500,
    cursor: "pointer",
    fontFamily: "inherit",
    transition: "all 0.15s",
  } as React.CSSProperties;
}

function getLogColor(log: string) {
  const lower = log.toLowerCase();
  if (lower.includes("error") || lower.includes("failed")) {
    return "var(--red)";
  }
  if (lower.includes("warn") || lower.includes("secret")) {
    return "var(--yellow)";
  }
  if (lower.includes("cleaning:") || lower.includes("removed junk") || lower.includes("skipped folder")) {
    return "var(--yellow)";
  }
  if (lower.includes("copying:") || lower.includes("uploading:") || lower.includes("upload") || lower.includes("success")) {
    return "var(--green)";
  }
  if (lower.includes("git:") || lower.includes("committing") || lower.includes("staging")) {
    return "var(--accent3)";
  }
  if (lower.includes("preparing:")) {
    return "var(--text2)";
  }
  return "var(--text2)";
}

function HelpModal({ onClose, tr }: { onClose: () => void; tr: (k: string) => string }) {
  const [tab, setTab] = useState<"how" | "updates" | "about">("how");
  const links = [
    { label: tr("website"), url: "https://lidpush.onrender.com", icon: <Globe size={14} color="var(--accent)" /> },
    { label: tr("documentation"), url: "https://lidprex.onrender.com/docs", icon: <BookOpen size={14} color="var(--accent3)" /> },
    { label: tr("report_issue"), url: "https://lidprex.onrender.com/support/report?product=lidpush", icon: <Bug size={14} color="var(--yellow)" /> },
  ];

  return (
    <div
      onClick={onClose}
      style={{
        position: "fixed", top: 40, left: 0, right: 0, bottom: 0, background: "rgba(0,0,0,0.7)",
        display: "flex", alignItems: "center", justifyContent: "center", zIndex: 300,
        backdropFilter: "blur(8px)",
      }}
      className="fade-in"
    >
      <div
        onClick={e => e.stopPropagation()}
        style={{
          background: "var(--surface)",
          border: "1px solid var(--border2)",
          borderRadius: 16,
          padding: "24px 28px",
          width: 540,
          maxHeight: "85vh",
          display: "flex",
          flexDirection: "column",
          gap: 16,
          boxShadow: "0 20px 40px rgba(0,0,0,0.4)",
          overflow: "hidden",
        }}
      >
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", borderBottom: "1px solid var(--border)", paddingBottom: 12 }}>
          <div>
            <h2 style={{ fontSize: 15, fontWeight: 700, display: "flex", alignItems: "center", gap: 8, color: "var(--text)", margin: 0 }}>
              <HelpCircle size={16} color="var(--accent)" />
              {tr("help_modal_title")}
            </h2>
            <p style={{ fontSize: 10, color: "var(--text2)", marginTop: 4, marginBottom: 0 }}>
              {tr("help_modal_subtitle")}
            </p>
          </div>
          <button
            onClick={onClose}
            style={{
              background: "none", border: "none", cursor: "pointer",
              color: "var(--text3)", display: "flex", padding: 4,
            }}
          >
            <X size={16} />
          </button>
        </div>

        <div style={{ display: "flex", gap: 6, padding: 3, background: "var(--surface2)", borderRadius: 8 }}>
          {([
            { id: "how", label: tr("help_tab_how") },
            { id: "updates", label: tf(tr, "help_tab_updates", "Updates") },
            { id: "about", label: tr("help_tab_about") },
          ] as const).map(item => (
            <button
              key={item.id}
              onClick={() => setTab(item.id)}
              style={{
                flex: 1,
                padding: "8px 10px",
                border: "none",
                borderRadius: 6,
                background: tab === item.id ? "var(--surface3)" : "transparent",
                color: tab === item.id ? "var(--accent)" : "var(--text2)",
                fontFamily: "inherit",
                fontSize: 11,
                fontWeight: 600,
                cursor: "pointer",
              }}
            >
              {item.label}
            </button>
          ))}
        </div>

        <div style={{ flex: 1, overflowY: "auto", display: "flex", flexDirection: "column", gap: 12, paddingRight: 4 }}>
          {tab === "how" ? (
            [
              { title: tr("help_step_1_title"), desc: tr("help_step_1_desc"), icon: <Search size={14} color="var(--accent)" /> },
              { title: tr("help_step_2_title"), desc: tr("help_step_2_desc"), icon: <FolderOpen size={14} color="var(--accent3)" /> },
              { title: tr("help_step_3_title"), desc: tr("help_step_3_desc"), icon: <Upload size={14} color="var(--green)" /> },
              { title: tr("help_step_4_title"), desc: tr("help_step_4_desc"), icon: <Shield size={14} color="var(--yellow)" /> },
            ].map((step, idx) => (
              <div
                key={idx}
                style={{
                  display: "flex",
                  gap: 12,
                  background: "var(--surface2)",
                  border: "1px solid var(--border)",
                  borderRadius: 10,
                  padding: "10px 12px",
                }}
              >
                <div style={{
                  width: 28, height: 28, borderRadius: 6,
                  background: "var(--surface3)",
                  display: "flex", alignItems: "center", justifyContent: "center",
                  flexShrink: 0,
                }}>
                  {step.icon}
                </div>
                <div>
                  <h4 style={{ fontSize: 11, fontWeight: 600, color: "var(--text)", margin: "0 0 2px 0" }}>{step.title}</h4>
                  <p style={{ fontSize: 10, color: "var(--text2)", lineHeight: 1.4, margin: 0 }}>{step.desc}</p>
                </div>
              </div>
            ))
          ) : tab === "updates" ? (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "0 2px" }}>
                <span style={{ fontSize: 11, fontWeight: 700, color: "var(--text)", display: "flex", alignItems: "center", gap: 6 }}>
                  <History size={13} color="var(--accent)" />
                  {tf(tr, "changelog_title", "Changelog")}
                </span>
                <span style={{ fontSize: 10, color: "var(--text3)" }}>
                  {tr("latest_updates")}
                </span>
              </div>

              {changelog.map(entry => (
                <div
                  key={entry.version}
                  style={{
                    background: "var(--surface2)",
                    border: "1px solid var(--border)",
                    borderRadius: 10,
                    padding: "12px 14px",
                    display: "flex",
                    flexDirection: "column",
                    gap: 8,
                  }}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                    <span style={{
                      fontSize: 10,
                      fontWeight: 700,
                      color: "var(--accent)",
                      background: "rgba(77,124,254,0.14)",
                      border: "1px solid rgba(77,124,254,0.3)",
                      padding: "2px 7px",
                      borderRadius: 5,
                      fontFamily: "'JetBrains Mono', ui-monospace, monospace",
                    }}>
                      v{entry.version}
                    </span>
                    <span style={{ fontSize: 12, fontWeight: 700, color: "var(--text)", flex: 1 }}>
                      {entry.title}
                    </span>
                    <span style={{ fontSize: 10, color: "var(--text3)" }}>
                      {entry.date}
                    </span>
                  </div>
                  <ul style={{
                    margin: 0,
                    paddingLeft: 16,
                    display: "flex",
                    flexDirection: "column",
                    gap: 4,
                    color: "var(--text2)",
                    fontSize: 10.5,
                    lineHeight: 1.45,
                  }}>
                    {entry.highlights.map((item, idx) => (
                      <li key={idx}>{item}</li>
                    ))}
                  </ul>
                </div>
              ))}

              <button
                onClick={() => shellOpen("https://github.com/Lidprex/Lidpush/blob/2.1.0/CHANGELOG.md")}
                style={{
                  width: "100%",
                  padding: "11px 14px",
                  background: "rgba(77,124,254,0.1)",
                  border: "1px solid rgba(77,124,254,0.32)",
                  borderRadius: 9,
                  color: "var(--accent)",
                  fontFamily: "inherit",
                  fontSize: 11,
                  fontWeight: 700,
                  cursor: "pointer",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 8,
                }}
              >
                <span style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <History size={14} />
                  {tr("view_full_changelog")}
                </span>
                <ExternalLink size={13} />
              </button>
            </div>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 14 }}>
              <img src={appIcon} alt="LidPush" width={68} height={68} style={{ objectFit: "contain" }} />
              <div style={{ textAlign: "center" }}>
                <h3 style={{ margin: 0, fontSize: 16, color: "var(--text)" }}>LidPush</h3>
                <p style={{ margin: "4px 0 0", fontSize: 11, color: "var(--text2)" }}>
                  {tr("app_version")} 2.1.0
                </p>
              </div>
              <p style={{ margin: 0, fontSize: 10.5, color: "var(--text2)", lineHeight: 1.5, textAlign: "center" }}>
                {tr("about_app_desc")}
              </p>

              <button
                onClick={() => shellOpen("https://lidprex.onrender.com/")}
                style={{
                  width: "100%",
                  padding: "12px 14px",
                  background: "linear-gradient(135deg, rgba(77,124,254,0.12) 0%, rgba(70,167,145,0.08) 100%)",
                  border: "1px solid rgba(77,124,254,0.35)",
                  borderRadius: 10,
                  color: "var(--text)",
                  cursor: "pointer",
                  display: "flex",
                  alignItems: "center",
                  gap: 12,
                  textAlign: "left",
                  fontFamily: "inherit",
                }}
              >
                <div style={{
                  width: 34,
                  height: 34,
                  borderRadius: 8,
                  background: "rgba(77,124,254,0.16)",
                  border: "1px solid rgba(77,124,254,0.3)",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  flexShrink: 0,
                  color: "var(--accent)",
                }}>
                  <Building2 size={16} />
                </div>
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div style={{ fontSize: 12, fontWeight: 700, color: "var(--text)" }}>
                    {tf(tr, "lidprex_website", "Lidprex")}
                  </div>
                  <div style={{ fontSize: 10, color: "var(--text2)", marginTop: 2 }}>
                    {tf(tr, "lidprex_desc", "Visit Lidprex official website")}
                  </div>
                </div>
                <ExternalLink size={14} color="var(--accent)" style={{ flexShrink: 0 }} />
              </button>

              <div style={{ width: "100%", display: "flex", flexDirection: "column", gap: 8 }}>
                {links.map(link => (
                  <button
                    key={link.label}
                    className="help-link-card"
                    onClick={() => shellOpen(link.url)}
                  >
                    <span style={{ display: "flex", alignItems: "center", gap: 9 }}>
                      {link.icon}
                      <span>{link.label}</span>
                    </span>
                    <ExternalLink size={13} color="var(--text3)" />
                  </button>
                ))}
                <button
                  className="help-link-card"
                  onClick={() => setTab("updates")}
                >
                  <span style={{ display: "flex", alignItems: "center", gap: 9 }}>
                    <History size={14} color="var(--accent)" />
                    <span>{tr("view_full_changelog")}</span>
                  </span>
                  <ChevronRight size={14} color="var(--text3)" />
                </button>
              </div>
            </div>
          )}
        </div>

        <button
          onClick={onClose}
          style={{
            ...btnStyle("primary"),
            width: "100%",
            padding: "10px 0",
            borderRadius: 8,
            fontSize: 12,
            marginTop: 4,
          }}
        >
          {tr("confirm")}
        </button>
      </div>
    </div>
  );
}

function WorkspaceSelectScreen({
  user, orgs, orgsLoading, hasMoreOrgs, showAllAccounts, tr, onSelect, onLoadMore
}: {
  user: GitHubUser;
  orgs: any[];
  orgsLoading: boolean;
  hasMoreOrgs: boolean;
  showAllAccounts: boolean;
  tr: (k: string) => string;
  onSelect: (ws: { type: "personal" | "org"; login: string; avatar_url?: string }) => void;
  onLoadMore: () => void;
}) {
  return (
    <div style={{
      flex: 1, display: "flex", alignItems: "center", justifyContent: "center",
      background: "var(--bg)",
    }}>
      <div className="fade-in" style={{
        background: "var(--surface)",
        border: "1px solid var(--border2)",
        borderRadius: "var(--radius-lg)",
        padding: "40px",
        textAlign: "center",
        width: 420,
        boxShadow: "0 20px 40px rgba(0,0,0,0.4)",
        display: "flex",
        flexDirection: "column",
        gap: 24,
      }}>
        <div>
          <h2 style={{ fontSize: 18, fontWeight: 700, letterSpacing: "-0.5px", marginBottom: 6 }}>
            {tr("workspace_selection_title")}
          </h2>
          <p style={{ fontSize: 11, color: "var(--text2)", lineHeight: 1.4 }}>
            {tr("workspace_selection_desc")}
          </p>
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 10, maxHeight: "250px", overflowY: "auto", paddingRight: 4 }}>
          <button
            onClick={() => onSelect({ type: "personal", login: user.login, avatar_url: user.avatar_url })}
            style={{
              display: "flex", alignItems: "center", gap: 12, padding: "12px 16px",
              background: "var(--surface2)", border: "1px solid var(--border)",
              borderRadius: "var(--radius)", color: "var(--text)", cursor: "pointer",
              textAlign: "left", transition: "all 0.2s",
            }}
            onMouseEnter={e => {
              e.currentTarget.style.background = "var(--surface3)";
              e.currentTarget.style.borderColor = "var(--accent)";
            }}
            onMouseLeave={e => {
              e.currentTarget.style.background = "var(--surface2)";
              e.currentTarget.style.borderColor = "var(--border)";
            }}
          >
            <img src={user.avatar_url} alt="" width={32} height={32} style={{ borderRadius: "50%" }} />
            <div style={{ flex: 1 }}>
              <div style={{ fontSize: 12, fontWeight: 600 }}>{user.name || user.login}</div>
              <div style={{ fontSize: 10, color: "var(--text2)" }}>{tr("personal_account")}</div>
            </div>
            <ChevronRight size={16} color="var(--text3)" />
          </button>

          {(showAllAccounts ? orgs : orgs.slice(0, 1)).map(org => (
            <button
              key={org.id}
              onClick={() => onSelect({ type: "org", login: org.login, avatar_url: org.avatar_url })}
              style={{
                display: "flex", alignItems: "center", gap: 12, padding: "12px 16px",
                background: "var(--surface2)", border: "1px solid var(--border)",
                borderRadius: "var(--radius)", color: "var(--text)", cursor: "pointer",
                textAlign: "left", transition: "all 0.2s",
              }}
              onMouseEnter={e => {
                e.currentTarget.style.background = "var(--surface3)";
                e.currentTarget.style.borderColor = "var(--accent)";
              }}
              onMouseLeave={e => {
                e.currentTarget.style.background = "var(--surface2)";
                e.currentTarget.style.borderColor = "var(--border)";
              }}
            >
              <img src={org.avatar_url} alt="" width={32} height={32} style={{ borderRadius: "20%" }} />
              <div style={{ flex: 1 }}>
                <div style={{ fontSize: 12, fontWeight: 600 }}>{org.login}</div>
                <div style={{ fontSize: 10, color: "var(--text2)" }}>{tr("org_account")}</div>
              </div>
              <ChevronRight size={16} color="var(--text3)" />
            </button>
          ))}

          {orgsLoading && (
            <div style={{
              display: "flex", alignItems: "center", justifyContent: "center", gap: 8,
              padding: "10px 0", color: "var(--text3)", fontSize: 11,
            }}>
              <RefreshCw size={12} className="spinner" color="var(--accent)" />
              <span>{tr("loading_accounts")}</span>
            </div>
          )}

          {!orgsLoading && !showAllAccounts && (hasMoreOrgs || orgs.length > 1) && (
            <button
              onClick={onLoadMore}
              style={{
                width: "100%", padding: "10px 0", background: "transparent",
                border: "1px solid var(--border2)", borderRadius: "var(--radius)",
                color: "var(--accent)", fontFamily: "inherit", fontSize: 11,
                fontWeight: 600, cursor: "pointer",
              }}
            >
              {tr("show_more_accounts")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}


export default function App() {
  const [lang, setLang] = useState<Lang>("en");
  const tr = (k: string) => t(lang, k);

  const [user, setUser] = useState<GitHubUser | null>(null);
  const [authed, setAuthed] = useState(false);
  const [authChecked, setAuthChecked] = useState(false);
  const [showHelp, setShowHelp] = useState(false);

  const [orgs, setOrgs] = useState<any[]>([]);
  const [orgsLoading, setOrgsLoading] = useState(false);
  const [orgPage, setOrgPage] = useState(1);
  const [hasMoreOrgs, setHasMoreOrgs] = useState(false);
  const [currentWorkspace, setCurrentWorkspace] = useState<{ type: "personal" | "org"; login: string; avatar_url?: string } | null>(null);
  const [showWorkspaceSelect, setShowWorkspaceSelect] = useState(false);
  const [showAllAccounts, setShowAllAccounts] = useState(false);
  const [restrictedRepo, setRestrictedRepo] = useState<string | null>(null);

  const [repos, setRepos] = useState<Repo[]>([]);
  const [reposLoading, setReposLoading] = useState(false);
  const [selectedRepo, setSelectedRepo] = useState<Repo | null>(null);
  const [repoPage, setRepoPage] = useState(1);
  const [hasMoreRepos, setHasMoreRepos] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [repoSearch, setRepoSearch] = useState("");
  const [inlineRepoQuery, setInlineRepoQuery] = useState("");
  const [localPath, setLocalPath] = useState("");
  const [detectedRepoSource, setDetectedRepoSource] = useState("");
  const [detectingRepo, setDetectingRepo] = useState(false);
  const selectedRepoRef = useRef<Repo | null>(null);
  const authedRef = useRef(false);
  const restrictedRepoRef = useRef<string | null>(null);
  const queuedScanPathRef = useRef<string | null>(null);
  const detectionSeqRef = useRef(0);
  selectedRepoRef.current = selectedRepo;
  authedRef.current = authed;
  restrictedRepoRef.current = restrictedRepo;
  const repoSearchAbortRef = useRef<AbortController | null>(null);
  const repoSearchCacheRef = useRef<Map<string, { repos: Repo[]; expiresAt: number }>>(new Map());
  const [logPanelVisible, setLogPanelVisible] = useState(
    () => localStorage.getItem("lidpush.logPanelVisible") !== "false"
  );

  const [visibilityFilter, setVisibilityFilter] = useState<"all" | "public" | "private">("all");
  const [sourceFilter, setSourceFilter] = useState<"all" | "owner" | "contributor">("all");

  const [logs, setLogs] = useState<string[]>([]);
  const [history, setHistory] = useState<PushRecord[]>([]);

  const addLog = (msg: string) =>
    setLogs(prev => [...prev, `[${new Date().toLocaleTimeString()}] ${msg}`]);

  const loadOrgsPage = async (page: number, reset: boolean = false): Promise<any[]> => {
    const perPage = 100;
    setOrgsLoading(true);
    try {
      const res = await API.listOrgs({ page, per_page: perPage });
      const fetched = res.orgs || [];
      setOrgs(prev => {
        if (reset) return fetched;
        const ids = new Set(prev.map(org => org.id));
        return [...prev, ...fetched.filter(org => !ids.has(org.id))];
      });
      setOrgPage(page);
      setHasMoreOrgs(fetched.length >= perPage);
      return fetched;
    } finally {
      setOrgsLoading(false);
    }
  };

  const loadAllOrgs = async (): Promise<any[]> => {
    const all: any[] = [];
    let page = 1;
    let reset = true;

    while (page <= 2) {
      const fetched = await loadOrgsPage(page, reset);
      if (fetched.length === 0) break;
      const existingIds = new Set(all.map(org => org.id));
      const newOrgs = fetched.filter(org => !existingIds.has(org.id));
      if (newOrgs.length === 0) break;
      all.push(...newOrgs);
      reset = false;
      page += 1;
    }

    return all;
  };

  const loadHistory = useCallback(() => {
    API.getPushHistory()
      .then(r => setHistory(r.history || []))
      .catch(e => {
        console.error("Failed to load push history:", e);
        setLogs(prev => [...prev, `[${new Date().toLocaleTimeString()}] Failed to load history from database`]);
      });
  }, []);

  useEffect(() => {
    const handleContextMenu = (e: MouseEvent) => {
      e.preventDefault();
    };
    document.addEventListener("contextmenu", handleContextMenu);
    return () => {
      document.removeEventListener("contextmenu", handleContextMenu);
    };
  }, []);

  const checkWorkspaceFlow = async (loggedInUser: GitHubUser, repoName?: string | null) => {
    setUser(loggedInUser);
    if (repoName) {
      setRestrictedRepo(repoName);
      setShowWorkspaceSelect(false);
      setOrgs([]);
      setCurrentWorkspace({ type: "personal", login: loggedInUser.login, avatar_url: loggedInUser.avatar_url });
      setAuthed(true);
      return;
    }
    setRestrictedRepo(null);
    setShowWorkspaceSelect(true);
    setShowAllAccounts(false);
    try {
      const userOrgs = await loadAllOrgs();
      if (userOrgs.length === 0) {
        setShowWorkspaceSelect(false);
        setCurrentWorkspace({ type: "personal", login: loggedInUser.login, avatar_url: loggedInUser.avatar_url });
        setAuthed(true);
      }
    } catch (e) {
      console.error("Failed to list orgs:", e);
      setShowWorkspaceSelect(false);
      setCurrentWorkspace({ type: "personal", login: loggedInUser.login, avatar_url: loggedInUser.avatar_url });
      setAuthed(true);
    }
  };

  const runFolderDetection = useCallback(async (path: string) => {
    const trimmed = path.trim();
    if (!trimmed || restrictedRepoRef.current) return;
    const seq = ++detectionSeqRef.current;
    setDetectingRepo(true);
    try {
      const result = await invoke<RepoDetectionResult | null>("detect_repo_for_path", { path: trimmed });
      if (seq !== detectionSeqRef.current) return;
      if (result?.candidate) {
        const repo = await API.getRepo(result.candidate.full_name);
        if (seq !== detectionSeqRef.current) return;
        setSelectedRepo(repo);
        setDetectedRepoSource(result.candidate.source);
        setRepoSearch(result.candidate.full_name);
        setInlineRepoQuery(result.candidate.full_name);
      } else if (result?.suggested_query) {
        setDetectedRepoSource("");
        setInlineRepoQuery(result.suggested_query);
        setRepoSearch(result.suggested_query);
      }
    } catch (error) {
      console.error("Failed to auto-detect repository:", error);
    } finally {
      if (seq === detectionSeqRef.current) {
        setDetectingRepo(false);
      }
    }
  }, []);

  const applyScanPath = useCallback(async (path: string) => {
    const trimmed = path.trim();
    if (!trimmed) return;
    setLocalPath(trimmed);
    if (!selectedRepoRef.current) {
      await runFolderDetection(trimmed);
    }
  }, [runFolderDetection]);

  useEffect(() => {
    let stopped = false;
    const check = async (attempt: number) => {
      try {
        const s = await API.getAuthStatus();
        if (stopped) return;
        if (s.authenticated && s.user) {
          try {
            await checkWorkspaceFlow(s.user, s.repo);
          } finally {
            if (!stopped) setAuthChecked(true);
          }
          return;
        }
        // Not signed in — show the sign-in screen right away.
        if (!stopped) setAuthChecked(true);
      } catch {
        if (!stopped && attempt < 30) {
          setTimeout(() => check(attempt + 1), 300);
        } else if (!stopped) {
          setAuthChecked(true);
        }
      }
    };
    check(0);
    return () => { stopped = true; };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    listen<string>("lidpush-scan-path", (event) => {
      const path = (event.payload || "").trim();
      if (!path) return;
      if (!authedRef.current) {
        queuedScanPathRef.current = path;
        return;
      }
      void applyScanPath(path);
    }).then(fn => { unlisten = fn; });
    return () => { unlisten?.(); };
  }, [applyScanPath]);

  useEffect(() => {
    if (!authed) return;
    let cancelled = false;
    (async () => {
      const queued = queuedScanPathRef.current;
      queuedScanPathRef.current = null;
      const pending = await invoke<string | null>("take_pending_scan_path").catch(() => null);
      if (cancelled) return;
      const pathToUse = pending && pending.trim() ? pending : queued;
      if (pathToUse && pathToUse.trim()) {
        await applyScanPath(pathToUse);
      }
    })();
    return () => { cancelled = true; };
  }, [authed, applyScanPath]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    listen("lidpush-auth-logout", () => {
      void handleLogout();
    }).then(fn => { unlisten = fn; });
    return () => { unlisten?.(); };
  }, []);

  useEffect(() => {
    if (!authChecked) return;
    invoke("set_tray_auth_state", {
      authState: user || authed ? "signed-in" : "signed-out",
    }).catch(() => {});
  }, [authChecked, user, authed]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    listen("lidpush-tray-login", async () => {
      try {
        await invoke("set_tray_auth_state", { authState: "signing-in" }).catch(() => {});
        const result = await API.getOAuthUrl();
        if (result?.url) await shellOpen(result.url);
        else throw new Error("OAuth URL was not returned");
      } catch (error) {
        await invoke("set_tray_auth_state", { authState: "signed-out" }).catch(() => {});
        console.error("Tray login failed:", error);
      }
    }).then(fn => { unlisten = fn; });
    return () => { unlisten?.(); };
  }, []);

  const loadRepos = useCallback(async (page: number, reset: boolean = false, query: string = "") => {
    if (!currentWorkspace) return;
    if (restrictedRepo) return;
    repoSearchAbortRef.current?.abort();
    const controller = new AbortController();
    repoSearchAbortRef.current = controller;
    if (page === 1) {
      setReposLoading(true);
    } else {
      setLoadingMore(true);
    }
    
    try {
      const org = currentWorkspace.type === "org" ? currentWorkspace.login : undefined;
      const visibility = visibilityFilter !== "all" ? visibilityFilter : undefined;
      const affiliation = currentWorkspace.type === "personal" 
        ? (sourceFilter === "owner" ? "owner" : sourceFilter === "contributor" ? "collaborator,organization_member" : undefined)
        : undefined;

      const res = await API.listRepos({
        org,
        type: currentWorkspace.type === "org" ? "member" : undefined,
        page,
        per_page: 100,
        visibility,
        affiliation,
        q: query || undefined,
        sort: "updated",
        direction: "desc",
        signal: controller.signal,
      });

      const fetched = res.repos || [];
      if (reset || page === 1) {
        setRepos(fetched);
      } else {
        setRepos(prev => {
          const existingIds = new Set(prev.map(r => r.id));
          const newRepos = fetched.filter(r => !existingIds.has(r.id));
          return [...prev, ...newRepos];
        });
      }
      setHasMoreRepos(fetched.length >= 100);
      setRepoPage(page);
    } catch (e) {
      console.error("Failed to load repos:", e);
      setHasMoreRepos(false);
    } finally {
      setReposLoading(false);
      setLoadingMore(false);
    }
  }, [currentWorkspace, restrictedRepo, visibilityFilter, sourceFilter]);

  const loadAllRepos = useCallback(async () => {
    if (!currentWorkspace) return;

    if (restrictedRepo) {
      setReposLoading(true);
      try {
        const repo = await API.getRepo(restrictedRepo);
        setRepos([repo]);
        setSelectedRepo(repo);
        setRepoPage(1);
        setHasMoreRepos(false);
      } catch (e) {
        console.error("Failed to load the selected repository:", e);
        setRepos([]);
        setSelectedRepo(null);
        setHasMoreRepos(false);
      } finally {
        setReposLoading(false);
      }
      return;
    }

    if (!repoSearch.trim()) {
      setReposLoading(true);
      setLoadingMore(false);
      const org = currentWorkspace.type === "org" ? currentWorkspace.login : undefined;
      const visibility = visibilityFilter !== "all" ? visibilityFilter : undefined;
      const affiliation = currentWorkspace.type === "personal"
        ? (sourceFilter === "owner" ? "owner" : sourceFilter === "contributor" ? "collaborator,organization_member" : undefined)
        : undefined;
      const allRepos: Repo[] = [];
      try {
        for (let page = 1; page <= 2; page += 1) {
          const res = await API.listRepos({
            org,
            type: currentWorkspace.type === "org" ? "member" : undefined,
            page,
            per_page: 100,
            visibility,
            affiliation,
            sort: "updated",
            direction: "desc",
          });
          const fetched = res.repos || [];
          if (fetched.length === 0) break;
          const existingIds = new Set(allRepos.map(repo => repo.id));
          const newRepos = fetched.filter(repo => !existingIds.has(repo.id));
          if (newRepos.length === 0) break;
          allRepos.push(...newRepos);
        }
        setRepos(allRepos);
        setRepoPage(allRepos.length >= 100 ? 2 : 1);
        setHasMoreRepos(allRepos.length >= 200);
      } catch (e) {
        console.error("Failed to load repos:", e);
        setRepos([]);
        setHasMoreRepos(false);
      } finally {
        setReposLoading(false);
      }
      return;
    }

    setReposLoading(true);
    setLoadingMore(false);
    const org = currentWorkspace.type === "org" ? currentWorkspace.login : undefined;
    const cacheKey = JSON.stringify({
      workspace: currentWorkspace,
      visibilityFilter,
      sourceFilter,
      query: repoSearch.trim(),
    });
    const cached = repoSearchCacheRef.current.get(cacheKey);
    if (cached && cached.expiresAt > Date.now()) {
      setRepos(cached.repos);
      setRepoPage(cached.repos.length >= 100 ? 2 : 1);
      setHasMoreRepos(cached.repos.length >= 200);
      setReposLoading(false);
      return;
    }

    repoSearchAbortRef.current?.abort();
    const controller = new AbortController();
    repoSearchAbortRef.current = controller;
    try {
      const params = {
        org,
        type: currentWorkspace.type === "org" ? "member" : undefined,
        visibility: visibilityFilter !== "all" ? visibilityFilter : undefined,
        affiliation: currentWorkspace.type === "personal"
          ? (sourceFilter === "owner"
              ? "owner"
              : sourceFilter === "contributor"
                ? "collaborator,organization_member"
                : undefined)
          : undefined,
        page: 1,
        per_page: 100,
        q: repoSearch.trim(),
        sort: "updated",
        direction: "desc",
        signal: controller.signal,
      };
      const first = await API.listRepos(params);
      if (controller.signal.aborted) return;
      let results = first.repos || [];
      if (results.length >= 100) {
        const second = await API.listRepos({ ...params, page: 2 });
        if (controller.signal.aborted) return;
        const seen = new Set(results.map(repo => repo.id));
        results = [...results, ...(second.repos || []).filter(repo => !seen.has(repo.id))];
      }
      repoSearchCacheRef.current.set(cacheKey, {
        repos: results,
        expiresAt: Date.now() + 30_000,
      });
      setRepos(results);
      setRepoPage(results.length >= 100 ? 2 : 1);
      setHasMoreRepos(results.length >= 200);
    } catch (e) {
      if ((e as DOMException)?.name !== "AbortError") {
        console.error("Failed to search repos:", e);
        setRepos([]);
        setHasMoreRepos(false);
      }
    } finally {
      if (!controller.signal.aborted) setReposLoading(false);
    }
  }, [currentWorkspace, restrictedRepo, repoSearch, loadRepos, visibilityFilter, sourceFilter]);

  useEffect(() => {
    repoSearchAbortRef.current?.abort();
    repoSearchCacheRef.current.clear();
  }, [currentWorkspace, visibilityFilter, sourceFilter]);

  useEffect(() => {
    if (!authed || !currentWorkspace) return;
    const timer = window.setTimeout(() => {
      loadAllRepos();
    }, repoSearch ? 250 : 0);
    return () => {
      window.clearTimeout(timer);
      repoSearchAbortRef.current?.abort();
    };
  }, [authed, currentWorkspace, visibilityFilter, sourceFilter, repoSearch, loadAllRepos]);

  useEffect(() => {
    if (!authed) return;
    loadHistory();
  }, [authed, loadHistory]);

  const handleAuth = (loggedInUser?: GitHubUser | null, repoName?: string | null) => {
    repoSearchAbortRef.current?.abort();
    repoSearchCacheRef.current.clear();
    if (loggedInUser) {
      checkWorkspaceFlow(loggedInUser, repoName);
    } else {
      API.getAuthStatus().then(status => {
        if (status.authenticated && status.user) {
          checkWorkspaceFlow(status.user);
        }
      });
    }
  };

  const handleLogout = async () => {
    await API.logout();
    await invoke("set_tray_auth_state", { authState: "signed-out" }).catch(() => {});
    repoSearchAbortRef.current?.abort();
    repoSearchCacheRef.current.clear();
    
    localStorage.clear();
    sessionStorage.clear();
    
    if (window.indexedDB) {
      const dbs = await window.indexedDB.databases?.() || [];
      dbs.forEach(db => {
        if (db.name) window.indexedDB.deleteDatabase(db.name);
      });
    }
    
    if ('caches' in window) {
      const names = await caches.keys();
      names.forEach(name => caches.delete(name));
    }
    
    setUser(null);
    setAuthed(false);
    setRepos([]);
    setSelectedRepo(null);
    setLocalPath("");
    setRepoSearch("");
    setInlineRepoQuery("");
    setDetectedRepoSource("");
    setDetectingRepo(false);
    queuedScanPathRef.current = null;
    detectionSeqRef.current += 1;
    setCurrentWorkspace(null);
    setShowWorkspaceSelect(false);
    setRestrictedRepo(null);
    setOrgs([]);
    setLang("en");
    setHistory([]);
    setLogs([]);
    setAuthChecked(true);
  };

  const handlePushComplete = (result: PushResult) => {
    if (result.success) {
      repoSearchCacheRef.current.clear();
      repoSearchAbortRef.current?.abort();
      addLog(`[OK] ${tr("push_success")} - ${result.files_pushed} files, commit ${result.commit_sha?.slice(0, 7)}`);
      if (result.files_cleaned > 0) addLog(`  Cleaned ${result.files_cleaned} junk files`);
      if (result.secrets_blocked > 0) addLog(`  Warning: ${result.secrets_blocked} secret(s) detected - review your files`);
      notify(`LidPush - ${tr("push_success")}`, `${result.files_pushed} files pushed to GitHub`);
      loadHistory();
      window.setTimeout(() => {
        void loadAllRepos();
      }, 250);
    } else if (result.error && !isForcePushError(result.error)) {
      addLog(`[ERROR] ${tr("push_failed")}: ${result.error}`);
      notify(`LidPush - ${tr("push_failed")}`, result.error ?? "");
    }
  };

  if (!authChecked) return (
    <div style={{ width: "100%", height: "100%", background: "var(--bg)", display: "flex", flexDirection: "column" }}>
      <Titlebar lang={lang} onLangChange={setLang} user={null} onLogout={() => {}} t={tr} onShowHelp={() => {}} />
      <div style={{ flex: 1, display: "flex", alignItems: "center", justifyContent: "center" }}>
        <RefreshCw size={20} className="spinner" color="var(--accent)" />
      </div>
    </div>
  );

  return (
    <div style={{ width: "100%", height: "100%", display: "flex", flexDirection: "column", background: "var(--bg)" }}>
      <Titlebar lang={lang} onLangChange={setLang} user={user} onLogout={handleLogout} t={tr} onShowHelp={() => setShowHelp(true)} />

      {showHelp && (
        <HelpModal onClose={() => setShowHelp(false)} tr={tr} />
      )}

      {!authed ? (
        showWorkspaceSelect && user ? (
          <WorkspaceSelectScreen
            user={user}
            orgs={orgs}
            orgsLoading={orgsLoading}
            hasMoreOrgs={hasMoreOrgs}
            showAllAccounts={showAllAccounts}
            tr={tr}
            onLoadMore={() => setShowAllAccounts(true)}
            onSelect={(ws) => {
              setCurrentWorkspace(ws);
              setAuthed(true);
              setShowWorkspaceSelect(false);
            }}
          />
        ) : (
          <AuthScreen onAuth={handleAuth} tr={tr} />
        )
      ) : (
        <div style={{ flex: 1, display: "flex", overflow: "hidden" }}>
          <Sidebar
            repos={repos}
            loading={reposLoading}
            selected={selectedRepo}
            onSelect={(repo) => {
              setDetectedRepoSource("");
              setSelectedRepo(repo);
            }}
            tr={tr}
            user={user}
            orgs={orgs}
            orgsLoading={orgsLoading}
            hasMoreOrgs={hasMoreOrgs}
            onLoadMoreOrgs={() => loadOrgsPage(orgPage + 1)}
            currentWorkspace={currentWorkspace}
            onWorkspaceChange={(ws) => {
              setCurrentWorkspace(ws);
              setSelectedRepo(null);
            }}
            visibilityFilter={visibilityFilter}
            setVisibilityFilter={setVisibilityFilter}
            sourceFilter={sourceFilter}
            setSourceFilter={setSourceFilter}
            repoPage={repoPage}
            hasMoreRepos={hasMoreRepos}
            loadingMore={loadingMore}
            onLoadMore={() => loadRepos(repoPage + 1, false, repoSearch)}
            searchQuery={repoSearch}
            onSearchChange={setRepoSearch}
          />
          <MainPanel
            repo={selectedRepo}
            tr={tr}
            onPushComplete={handlePushComplete}
            onPushLog={addLog}
            onShowHelp={() => setShowHelp(true)}
            logs={logs}
            localPath={localPath}
            onLocalPathChange={setLocalPath}
            inlineRepoQuery={inlineRepoQuery}
            onInlineRepoQueryChange={setInlineRepoQuery}
            onSelectRepo={(repo) => {
              setDetectedRepoSource("");
              setSelectedRepo(repo);
            }}
            onDetectFolder={(path) => {
              void runFolderDetection(path);
            }}
            detectedRepoSource={detectedRepoSource}
            detectingRepo={detectingRepo}
          />
          <LogPanel
            logs={logs}
            history={history}
            visible={logPanelVisible}
            onClear={() => setLogs([])}
            onToggle={() => {
              const next = !logPanelVisible;
              setLogPanelVisible(next);
              localStorage.setItem("lidpush.logPanelVisible", String(next));
            }}
            tr={tr}
          />
        </div>
      )}
    </div>
  );
}
