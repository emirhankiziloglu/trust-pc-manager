import { useEffect, useMemo, useState } from 'react';
import type { ComponentType } from 'react';
import { Box, Tab, Tabs } from '@mui/material';
import { listen } from '@tauri-apps/api/event';
import { api } from '../api';
import { useActive, useApp, useLoad } from '../app-context';
import { Failed, Page } from '../ui';
import { AdvancedPage } from './gaming/AdvancedPage';
import { BackgroundPage } from './gaming/BackgroundPage';
import { BenchPage } from './gaming/BenchPage';
import { Dashboard } from './gaming/Dashboard';
import { Library } from './gaming/Library';
import { LivePage } from './gaming/LivePage';
import { BoostPage, ProfilesPage } from './gaming/Profiles';
import { SessionsPage } from './gaming/SessionsPage';
import { BoosterContext, useLive } from './gaming/shared';
import type { Booster, TabId } from './gaming/shared';

const views: Record<TabId, ComponentType> = {
  home: Dashboard, library: Library, boost: BoostPage, live: LivePage, background: BackgroundPage, profiles: ProfilesPage, bench: BenchPage, sessions: SessionsPage, advanced: AdvancedPage,
};
const all = Object.keys(views) as TabId[];
const easy: TabId[] = ['home', 'library', 'boost', 'live', 'sessions'];

export function Gaming() {
  const { t, expert } = useApp();
  const active = useActive();
  const [tab, setTab] = useState<TabId>('home');
  const { data, error, reload } = useLoad(async () => {
    const [now, status, games] = await Promise.all([api.profile(), api.boosterStatus(), api.games()]);
    return { now, status, games };
  });
  const [pictures, setPictures] = useState<Record<string, string>>({});
  const count = data?.games.length;
  useEffect(() => {
    if (count) api.gamePictures().then(setPictures, () => {});
  }, [count]);
  useEffect(() => {
    const off = listen('profile', () => void reload());
    return () => void off.then((f) => f());
  }, [reload]);
  const live = useLive(active && ['home', 'library', 'live', 'bench'].includes(tab));
  const value = useMemo<Booster>(() => ({ now: data?.now ?? null, status: data?.status, games: data?.games, pictures, live, reload, open: setTab }), [data, pictures, live, reload]);
  const tabs = expert ? all : all.filter((x) => easy.includes(x) || x === tab);
  const View = views[tab];
  return (
    <Page title={t('nav.gaming')} about={t('gb.about')}>
      <Tabs value={tab} onChange={(_, v: TabId) => setTab(v)} variant="scrollable" scrollButtons="auto" sx={{ flexShrink: 0, my: -1, '& .MuiTab-root': { px: 1.5, minWidth: 0 } }}>
        {tabs.map((x) => <Tab key={x} value={x} label={t(`gb.tab.${x}`)} />)}
      </Tabs>
      {error && <Failed error={error} retry={reload} />}
      <BoosterContext.Provider value={value}>
        <Box key={tab} sx={{ display: 'flex', flexDirection: 'column', gap: 2, flex: 1, minHeight: 0, overflowY: 'auto', mx: -3, mb: -3, px: 3, pt: 1, pb: 3, animation: 'rise .25s', '& > *': { flexShrink: 0 } }}><View /></Box>
      </BoosterContext.Provider>
    </Page>
  );
}
