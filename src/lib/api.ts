// Internal API client — talks to Axum server on random localhost port

import { invoke } from "@tauri-apps/api/core";
let pendingOAuthRequest: Promise<any> | null = null;
let _port: number | null = null;
let _secret: string | null = null;

async function getConfig() {
  if (!_port) {
    _port = await invoke<number>("get_server_port");
    _secret = await invoke<string>("get_app_secret");
  }
  return { port: _port, secret: _secret! };
}

async function api<T = unknown>(
  path: string,
  options: RequestInit = {}
): Promise<T> {
  const { port, secret } = await getConfig();
  const url = `http://127.0.0.1:${port}${path}`;
  const res = await fetch(url, {
    ...options,
    headers: {
      "Content-Type": "application/json",
      "x-lidpush-secret": secret,
      ...options.headers,
    },
  });
  const data = await res.json().catch(() => ({ error: res.statusText }));
  if (!res.ok && typeof (data as PushResult).success !== "boolean") {
    throw new Error((data as { error?: string }).error ?? "Request failed");
  }
  return data as T;
}


export const API = {
  getOAuthUrl: () => {
    if (pendingOAuthRequest) {
      console.log("OAuth request already in progress, returning existing promise");
      return pendingOAuthRequest;
    }
    pendingOAuthRequest = api<{ url: string; message: string }>("/auth/url");
    pendingOAuthRequest.finally(() => {
      pendingOAuthRequest = null;
    });
    return pendingOAuthRequest;
  },
  
  getAuthStatus: () =>
    api<{ authenticated: boolean; user: GitHubUser | null; repo: string | null }>("/auth/status"),

  authenticatePat: (token: string, repo?: string) =>
    api<{ user: GitHubUser; repo: string | null }>("/auth/pat", {
      method: "POST",
      body: JSON.stringify({ token, repo }),
    }),
    
  logout: () => api("/auth/logout", { method: "POST" }),

  listRepos: (params?: {
    org?: string;
    page?: number;
    per_page?: number;
    visibility?: string;
    type?: string;
    affiliation?: string;
    q?: string;
    sort?: string;
    direction?: string;
    signal?: AbortSignal;
  }) => {
    const q = new URLSearchParams();
    if (params) {
      if (params.org) q.set("org", params.org);
      if (params.page) q.set("page", String(params.page));
      if (params.per_page) q.set("per_page", String(params.per_page));
      if (params.visibility) q.set("visibility", params.visibility);
      if (params.type) q.set("type", params.type);
      if (params.affiliation) q.set("affiliation", params.affiliation);
      if (params.q) q.set("q", params.q);
      if (params.sort) q.set("sort", params.sort);
      if (params.direction) q.set("direction", params.direction);
    }
    const qs = q.toString();
    return api<{ repos: Repo[] }>(`/github/repos${qs ? "?" + qs : ""}`, { signal: params?.signal });
  },
  
  listOrgs: (params?: { page?: number; per_page?: number }) => {
    const q = new URLSearchParams();
    if (params?.page) q.set("page", String(params.page));
    if (params?.per_page) q.set("per_page", String(params.per_page));
    const qs = q.toString();
    return api<{ orgs: GitHubOrg[] }>(`/github/orgs${qs ? "?" + qs : ""}`);
  },
  
  getRepo: (full_name: string) =>
    api<{ repo: Repo }>(`/github/repo?full_name=${encodeURIComponent(full_name)}`)
      .then(r => r.repo),

  pushProject: (payload: PushPayload, signal?: AbortSignal) => {
    const {
      repo_full_name,
      local_path,
      commit_message,
      upload_mode,
      keep_files,
      clean_before_push,
      is_private,
    } = payload;
    return api<PushResult>("/push/upload", {
      method: "POST",
      body: JSON.stringify({
        repo_full_name,
        local_path,
        commit_message,
        upload_mode,
        force_push: payload.force_push ?? false,
        keep_files,
        clean_before_push,
        is_private,
        preview_secrets: payload.preview_secrets,
        preview_lines_of_code: payload.preview_lines_of_code,
        preview_total_size_mb: payload.preview_total_size_mb,
        preview_clean_size_mb: payload.preview_clean_size_mb,
      }),
      signal,
    });
  },
    
  cancelPush: async () => {
    return api<any>("/push/cancel", {
      method: "POST",
      body: JSON.stringify({}),
    });
  },
  
  scanProject: async (local_path: string, keep_files?: string[]) => {
    const { secret } = await getConfig();
    return api<ScanResult>("/push/scan", {
      method: "POST",
      body: JSON.stringify({ local_path, secret, keep_files }),
    });
  },

  listProjectFiles: async (local_path: string): Promise<ListedFile[]> => {
    const { secret } = await getConfig();
    return api<ListedFile[]>("/push/files", {
      method: "POST",
      body: JSON.stringify({ local_path, secret }),
    });
  },
  
  getPushHistory: async () => {
    const raw = await api<{ history: Array<Record<string, unknown>> }>("/push/history");
    const history = (raw.history ?? []).map((h) => ({
      id: h.id as number,
      repo_name: h.repoName as string,
      repo_url: (h.repoUrl as string) ?? "",
      is_private: (h.isPrivate as boolean) ?? false,
      files_pushed: (h.filesPushed as number) ?? 0,
      files_cleaned: (h.filesCleaned as number) ?? 0,
      secrets_blocked: (h.secretsBlocked as number) ?? 0,
      total_size_mb: (h.totalSizeMb as number) ?? 0,
      clean_size_mb: (h.cleanSizeMb as number) ?? 0,
      lines_of_code: (h.linesOfCode as number) ?? 0,
      created_at: (h.createdAt as string) ?? new Date().toISOString(),
    })) as PushRecord[];
    return { history };
  },
};

export interface GitHubOrg {
  id: number;
  login: string;
  avatar_url: string;
  description: string | null;
}

export interface GitHubUser {
  id: number;
  login: string;
  name: string | null;
  avatar_url: string;
  email: string | null;
}

export interface Repo {
  id: number;
  name: string;
  full_name: string;
  description: string | null;
  private: boolean;
  html_url: string;
  updated_at: string;
  language: string | null;
  stargazers_count: number;
  default_branch: string;
}

export interface RepoDetectionCandidate {
  full_name: string;
  owner: string;
  name: string;
  html_url: string;
  source: string;
}

export interface RepoDetectionResult {
  candidate: RepoDetectionCandidate | null;
  suggested_query: string | null;
}

export interface PushPayload {
  secret?: string;
  repo_full_name: string;
  local_path: string;
  commit_message?: string;
  clean_before_push: boolean;
  is_private?: boolean;
  force_push?: boolean;
  upload_mode?: "update" | "replace";
  keep_files?: string[];
  preview_secrets?: number;
  preview_lines_of_code?: number;
  preview_total_size_mb?: number;
  preview_clean_size_mb?: number;
}

export interface PushResult {
  success: boolean;
  files_pushed: number;
  files_cleaned: number;
  secrets_blocked: number;
  total_size_mb: number;
  clean_size_mb: number;
  lines_of_code: number;
  commit_sha: string | null;
  error: string | null;
}

export interface ScanResult {
  total_files: number;
  clean_files: number;
  total_size_mb: number;
  clean_size_mb: number;
  skipped_dirs: number;
  skipped_files: number;
  secrets_found: number;
  lines_of_code: number;
}

export interface ListedFile {
  name: string;
  path: string;
}

export interface PushRecord {
  id: number;
  repo_name: string;
  repo_url: string;
  is_private: boolean;
  files_pushed: number;
  files_cleaned: number;
  secrets_blocked: number;
  total_size_mb: number;
  clean_size_mb: number;
  lines_of_code: number;
  created_at: string;
}

export function isForcePushError(msg: string | null | undefined): boolean {
  if (!msg) return false;
  const lower = msg.toLowerCase();
  return lower.includes("force push required")
    || lower.includes("forcerequired")
    || lower.includes("waiting for user confirmation")
    || lower.includes("notfastforward")
    || lower.includes("408");
}
