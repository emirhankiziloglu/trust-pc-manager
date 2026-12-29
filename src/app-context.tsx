import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { listen } from '@tauri-apps/api/event';
import type { Info, Progress, Settings } from './api';
import type { Lang, T } from './i18n';
import { errorText } from './util';

export type PageId =
  | 'home' | 'cleaner' | 'startup' | 'services' | 'monitor' | 'apps' | 'updates' | 'disk' | 'dupes' | 'dev'
  | 'privacy' | 'gaming' | 'repair' | 'schedule' | 'history' | 'passwords' | 'screenshot' | 'colors' | 'settings' | 'toolbox' | 'windows' | 'install';

export type Ask = { title: string; text?: string; items?: string[]; action: string; danger?: boolean };

export type AppContext = {
  info: Info;
  settings: Settings;
  /** Resolves to false (after showing why) when Windows refused the change. */
  save: (change: Partial<Settings>) => Promise<boolean>;
  t: T;
  lang: Lang;
  expert: boolean;
  go: (page: PageId) => void;
  toast: (text: string, kind?: 'success' | 'error' | 'info') => void;
  fail: (e: unknown) => void;
  ask: (question: Ask) => Promise<boolean>;
};

export const Context = createContext<AppContext | null>(null);
export const useApp = () => useContext(Context)!;

/** Whether the page is on screen. Visited pages stay mounted so results survive navigation. */
export const Active = createContext(true);
export const useActive = () => useContext(Active);

/** Loads when the page is shown, and again (quietly) each time it is shown. */
export function useLoad<V>(load: () => Promise<V>) {
  const { t } = useApp();
  const active = useActive();
  const [data, setData] = useState<V>();
  const [error, setError] = useState<string>();
  const loader = useRef(load);
  loader.current = load;
  const reload = useCallback(async () => {
    try {
      setData(await loader.current());
      setError(undefined);
    } catch (e) {
      setError(errorText(e, t));
    }
  }, [t]);
  useEffect(() => {
    if (active) void reload();
  }, [active, reload]);
  return { data, setData, error, reload };
}

/** Runs work with a busy flag and shows errors. `busy` is a label for what is running. */
export function useWork() {
  const { fail } = useApp();
  const [busy, setBusy] = useState<string | null>(null);
  const run = useCallback(
    async (name: string, work: () => Promise<void>) => {
      setBusy(name);
      try {
        await work();
      } catch (e) {
        fail(e);
      } finally {
        setBusy(null);
      }
    },
    [fail],
  );
  return { busy, run };
}

export function useProgress(job: string, running: boolean): Progress | null {
  const [progress, setProgress] = useState<Progress | null>(null);
  useEffect(() => {
    if (!running) return setProgress(null);
    const off = listen<Progress>('progress', (e) => {
      if (e.payload.job === job) setProgress(e.payload);
    });
    return () => void off.then((f) => f());
  }, [job, running]);
  return progress;
}

export type Children = { children?: ReactNode };
