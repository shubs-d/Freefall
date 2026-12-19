import { useCallback, useEffect, useRef, useState } from "react";
import { ipc } from "./ipc";

/** Minimal query hook over the IPC layer: `{ data, loading, error, reload }`. */
export function useIpcQuery<T>(cmd: string, args?: Record<string, unknown>) {
  const [data, setData] = useState<T | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const argsKey = JSON.stringify(args ?? {});
  const alive = useRef(true);

  const reload = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const result = await ipc<T>(cmd, JSON.parse(argsKey) as Record<string, unknown>);
      if (alive.current) setData(result);
    } catch (err) {
      if (alive.current) setError(String(err));
    } finally {
      if (alive.current) setLoading(false);
    }
  }, [cmd, argsKey]);

  useEffect(() => {
    alive.current = true;
    void reload();
    return () => {
      alive.current = false;
    };
  }, [reload]);

  return { data, loading, error, reload, setData };
}
