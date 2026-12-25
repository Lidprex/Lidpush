import { useCallback, useEffect, useMemo, useRef, useState } from "react";

const MAX_PAGES = 100;

type Fetchers<R> = {
  list: (params: any) => Promise<{ repos?: R[] }>;
  get: (fullName: string) => Promise<R>;
};

type Options = {
  workspace: { type: "personal" | "org"; login: string } | null;
  account?: string;
  restrictedRepo: string | null;
  visibility: "all" | "public" | "private";
  source: "all" | "owner" | "contributor";
  search: string;
};

/** Loads every repository of a workspace once, then searches it in memory. */
export function useRepos<R extends { id: number; full_name: string }>(api: Fetchers<R>, opts: Options) {
  const { workspace, account, restrictedRepo, visibility, source, search } = opts;
  const [all, setAll] = useState<R[]>([]);
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const request = useRef<AbortController | null>(null);

  const reload = useCallback(async () => {
    request.current?.abort();
    const controller = new AbortController();
    request.current = controller;
    if (!workspace) return;

    setLoading(true);
    try {
      if (restrictedRepo) {
        const repo = await api.get(restrictedRepo);
        if (!controller.signal.aborted) setAll([repo]);
        return;
      }

      const personal = workspace.type === "personal";
      const affiliation = !personal || source === "all" ? undefined
        : source === "owner" ? "owner" : "collaborator,organization_member";
      const found = new Map<number, R>();

      // The server may return fewer than per_page, so only an empty
      // or repeated page means we reached the end.
      for (let page = 1; page <= MAX_PAGES; page++) {
        const res = await api.list({
          org: personal ? undefined : workspace.login,
          type: personal ? undefined : "member",
          visibility: visibility === "all" ? undefined : visibility,
          affiliation,
          page,
          per_page: 100,
          sort: "updated",
          direction: "desc",
          signal: controller.signal,
        });
        if (controller.signal.aborted) return;

        const before = found.size;
        for (const repo of res.repos ?? []) found.set(repo.id, repo);
        if (found.size === before) break;

        setAll([...found.values()]);
        setLoading(false);
        setLoadingMore(true);
      }
      if (found.size === 0) setAll([]);
    } catch (error) {
      if (!controller.signal.aborted) console.error("Failed to load repos:", error);
    } finally {
      if (request.current === controller) {
        setLoading(false);
        setLoadingMore(false);
      }
    }
  }, [api, workspace, restrictedRepo, visibility, source]);

  // A different account or filter must never show the previous list.
  useEffect(() => {
    setAll([]);
    setLoading(false);
    setLoadingMore(false);
    void reload();
    return () => request.current?.abort();
  }, [reload, account]);

  const repos = useMemo(() => {
    const query = search.trim().toLowerCase();
    return query ? all.filter(r => r.full_name.toLowerCase().includes(query)) : all;
  }, [all, search]);

  return { repos, loading, loadingMore, reload };
}
