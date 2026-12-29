import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ComponentType } from 'react';
import {
  Alert, Badge, Box, Button, Dialog, DialogActions, DialogContent, DialogTitle, IconButton, List, ListItemButton, ListItemIcon, ListItemText,
  Snackbar, Stack, Tab, Tabs, ToggleButton, ToggleButtonGroup, Tooltip, Typography,
} from '@mui/material';
import { useColorScheme } from '@mui/material/styles';
import type { SvgIconComponent } from '@mui/icons-material';
import AppsIcon from '@mui/icons-material/AppsRounded';
import AutoMode from '@mui/icons-material/EventRepeatRounded';
import CleaningIcon from '@mui/icons-material/CleaningServicesRounded';
import CloseIcon from '@mui/icons-material/CloseRounded';
import CodeIcon from '@mui/icons-material/CodeRounded';
import ColorsIcon from '@mui/icons-material/ColorizeRounded';
import CopyIcon from '@mui/icons-material/FileCopyRounded';
import GameIcon from '@mui/icons-material/SportsEsportsRounded';
import HistoryIcon from '@mui/icons-material/HistoryRounded';
import MaxIcon from '@mui/icons-material/CropSquareRounded';
import MinIcon from '@mui/icons-material/RemoveRounded';
import MonitorIcon from '@mui/icons-material/MonitorHeartRounded';
import PasswordIcon from '@mui/icons-material/PasswordRounded';
import PrivacyIcon from '@mui/icons-material/VisibilityOffRounded';
import RepairIcon from '@mui/icons-material/BuildRounded';
import ScanIcon from '@mui/icons-material/RadarRounded';
import ServicesIcon from '@mui/icons-material/SettingsSuggestRounded';
import ScreenshotIcon from '@mui/icons-material/ScreenshotMonitorRounded';
import SettingsIcon from '@mui/icons-material/SettingsRounded';
import StartupIcon from '@mui/icons-material/RocketLaunchRounded';
import StorageIcon from '@mui/icons-material/PieChartRounded';
import ToolboxIcon from '@mui/icons-material/HandymanRounded';
import WindowsIcon from '@mui/icons-material/TuneRounded';
import InstallIcon from '@mui/icons-material/DownloadRounded';
import UpdateIcon from '@mui/icons-material/SystemUpdateAltRounded';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from './api';
import type { Info, Settings } from './api';
import { Active, Context } from './app-context';
import type { AppContext, Ask, PageId } from './app-context';
import { translate } from './i18n';
import type { Key, T } from './i18n';
import logo from './logo.svg';
import { Apps } from './pages/Apps';
import { Cleaner } from './pages/Cleaner';
import { ColorsPage } from './pages/Colors';
import { Developer } from './pages/Developer';
import { Disk } from './pages/Disk';
import { Duplicates } from './pages/Duplicates';
import { Gaming } from './pages/Gaming';
import { History } from './pages/History';
import { Home } from './pages/Home';
import { Install } from './pages/Install';
import { MonitorPage } from './pages/Monitor';
import { Passwords } from './pages/Passwords';
import { Privacy } from './pages/Privacy';
import { Repair } from './pages/Repair';
import { SchedulePage } from './pages/Schedule';
import { ScreenshotPage } from './pages/Screenshot';
import { Services } from './pages/Services';
import { SettingsPage } from './pages/Settings';
import { Startup } from './pages/Startup';
import { Toolbox } from './pages/Toolbox';
import { Updates } from './pages/Updates';
import { WindowsPage } from './pages/Windows';
import { errorText } from './util';

const pages: Record<PageId, { icon: SvgIconComponent; view: ComponentType }> = {
  home: { icon: ScanIcon, view: Home },
  cleaner: { icon: CleaningIcon, view: Cleaner },
  startup: { icon: StartupIcon, view: Startup },
  services: { icon: ServicesIcon, view: Services },
  monitor: { icon: MonitorIcon, view: MonitorPage },
  apps: { icon: AppsIcon, view: Apps },
  updates: { icon: UpdateIcon, view: Updates },
  install: { icon: InstallIcon, view: Install },
  windows: { icon: WindowsIcon, view: WindowsPage },
  disk: { icon: StorageIcon, view: Disk },
  dupes: { icon: CopyIcon, view: Duplicates },
  dev: { icon: CodeIcon, view: Developer },
  privacy: { icon: PrivacyIcon, view: Privacy },
  gaming: { icon: GameIcon, view: Gaming },
  repair: { icon: RepairIcon, view: Repair },
  schedule: { icon: AutoMode, view: SchedulePage },
  screenshot: { icon: ScreenshotIcon, view: ScreenshotPage },
  colors: { icon: ColorsIcon, view: ColorsPage },
  passwords: { icon: PasswordIcon, view: Passwords },
  history: { icon: HistoryIcon, view: History },
  settings: { icon: SettingsIcon, view: SettingsPage },
  toolbox: { icon: ToolboxIcon, view: Toolbox },
};
export const pageIcon = (id: PageId) => pages[id].icon;

const easyTabs: PageId[] = ['home', 'gaming', 'apps', 'updates', 'toolbox'];
const rail: [Key | null, PageId[]][] = [
  [null, ['home']],
  ['group.clean', ['cleaner', 'disk', 'dupes', 'dev']],
  ['group.speed', ['monitor', 'startup', 'services', 'gaming']],
  ['group.programs', ['apps', 'install', 'updates']],
  ['group.daily', ['windows', 'screenshot', 'colors', 'passwords']],
  ['group.protect', ['privacy', 'repair', 'schedule', 'history']],
];

function WindowButtons({ t }: { t: T }) {
  const w = getCurrentWindow();
  const sx = { borderRadius: 0, width: 46, height: 1, color: 'text.secondary' };
  return (
    <Stack direction="row" sx={{ alignSelf: 'stretch' }}>
      <IconButton sx={sx} aria-label={t('win.min')} onClick={() => w.minimize()}><MinIcon fontSize="small" /></IconButton>
      <IconButton sx={sx} aria-label={t('win.max')} onClick={() => w.toggleMaximize()}><MaxIcon sx={{ fontSize: 16 }} /></IconButton>
      <IconButton sx={{ ...sx, '&:hover': { bgcolor: '#C42B1C', color: '#fff' } }} aria-label={t('win.close')} onClick={() => w.close()}><CloseIcon fontSize="small" /></IconButton>
    </Stack>
  );
}

function Shell({ info, initial }: { info: Info; initial: Settings }) {
  const [settings, setSettings] = useState(initial);
  const [page, setPage] = useState<PageId>('home');
  const [visited, setVisited] = useState<PageId[]>(['home']);
  const [toast, setToast] = useState<{ text: string; kind: 'success' | 'error' | 'info'; n: number } | null>(null);
  const [question, setQuestion] = useState<(Ask & { answer: (yes: boolean) => void }) | null>(null);
  const [open, setOpen] = useState(false);
  const [newVersion, setNewVersion] = useState(false);
  const { setMode } = useColorScheme();
  const current = useRef(settings);

  const lang = settings.language === 'system' ? (info.turkish ? 'tr' : 'en') : settings.language;
  const expert = settings.mode === 'expert';
  const t = useCallback<T>((k, v) => translate(lang, k, v), [lang]);
  const show = useCallback<AppContext['toast']>((text, kind = 'success') => setToast((old) => ({ text, kind, n: (old?.n ?? 0) + 1 })), []);
  const fail = useCallback((e: unknown) => show(errorText(e, t), (e as { code?: string })?.code === 'cancelled' ? 'info' : 'error'), [show, t]);
  const go = useCallback((id: PageId) => {
    setPage(id);
    setVisited((v) => (v.includes(id) ? v : [...v, id]));
  }, []);
  useEffect(() => {
    // Another window of ours asks for a page.
    const off = listen<PageId>('go', (e) => go(e.payload));
    return () => void off.then((f) => f());
  }, [go]);
  const save = useCallback<AppContext['save']>(async (change) => {
    try {
      current.current = await api.saveSettings({ ...current.current, ...change });
      setSettings(current.current);
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }, [fail]);
  const ask = useCallback<AppContext['ask']>((q) => new Promise((answer) => { setQuestion({ ...q, answer }); setOpen(true); }), []);

  useEffect(() => setMode(settings.theme), [settings.theme, setMode]);
  useEffect(() => { document.documentElement.lang = lang; }, [lang]);
  useEffect(() => {
    // An unreachable server is not worth a message at start; Settings shows the reason on request.
    if (initial.check_updates) api.checkSelf().then((v) => setNewVersion(!!v), () => {});
  }, [initial.check_updates]);

  const ctx = useMemo<AppContext>(
    () => ({ info, settings, save, t, lang, expert, go, toast: show, fail, ask }),
    [info, settings, save, t, lang, expert, go, show, fail, ask],
  );
  const answer = (yes: boolean) => { question?.answer(yes); setOpen(false); };
  const label = (id: PageId) => t(`nav.${id}`);
  const tab = easyTabs.includes(page) ? page : page === 'settings' ? false : 'toolbox';

  const railItem = (id: PageId) => {
    const Icon = pages[id].icon;
    return (
      <ListItemButton
        key={id} selected={page === id} aria-current={page === id ? 'page' : undefined} onClick={() => go(id)}
        sx={{ borderRadius: 5, minHeight: 30, py: 0, px: 1.75, '&.Mui-selected, &.Mui-selected:hover': { bgcolor: 'tonal.main', color: 'tonal.text', '& svg': { color: 'tonal.text' } } }}
      >
        <ListItemIcon sx={{ minWidth: 34 }}>
          <Badge color="error" variant="dot" invisible={id !== 'settings' || !newVersion}><Icon sx={{ fontSize: 20 }} /></Badge>
        </ListItemIcon>
        <ListItemText primary={label(id)} slotProps={{ primary: { noWrap: true, sx: { fontWeight: page === id ? 650 : 500 } } }} />
      </ListItemButton>
    );
  };

  return (
    <Context.Provider value={ctx}>
      <Stack sx={{ height: 1 }}>
        <Stack component="header" direction="row" data-tauri-drag-region sx={{ height: 52, alignItems: 'center', pl: 2, gap: 1.25, flexShrink: 0 }}>
          <Box component="img" src={logo} alt="" sx={{ height: 26, pointerEvents: 'none' }} />
          <Typography sx={{ fontWeight: 700, pointerEvents: 'none', whiteSpace: 'nowrap' }}>TRust PC Manager</Typography>
          <Box data-tauri-drag-region sx={{ flex: 1, alignSelf: 'stretch', display: 'flex', justifyContent: 'center' }}>
            {!expert && (
              <Tabs value={tab} component="nav" sx={{ alignSelf: 'flex-end' }}>
                {/* onClick, not onChange: on a tool's page this tab is already selected and still has to lead back to the list. */}
                {easyTabs.map((id) => <Tab key={id} value={id} label={label(id)} onClick={() => go(id)} />)}
              </Tabs>
            )}
          </Box>
          <ToggleButtonGroup
            exclusive size="small" color="primary" value={settings.mode} aria-label={t('mode.label')}
            onChange={(_, mode: Settings['mode'] | null) => mode && void save({ mode })}
          >
            <ToggleButton value="easy">{t('mode.easy')}</ToggleButton>
            <ToggleButton value="expert">{t('mode.expert')}</ToggleButton>
          </ToggleButtonGroup>
          {!expert && (
            <Tooltip title={t('nav.settings')}>
              <IconButton aria-label={t('nav.settings')} color={page === 'settings' ? 'primary' : 'default'} onClick={() => go('settings')}>
                <Badge color="error" variant="dot" invisible={!newVersion}><SettingsIcon fontSize="small" /></Badge>
              </IconButton>
            </Tooltip>
          )}
          <WindowButtons t={t} />
        </Stack>
        <Stack direction="row" sx={{ flex: 1, minHeight: 0 }}>
          {expert && (
            <Stack component="nav" sx={{ width: 212, flexShrink: 0, px: 1, pb: 1 }}>
              <Box sx={{ flex: 1, minHeight: 0, overflowY: 'auto' }}>
                {rail.map(([group, ids]) => (
                  <List key={group ?? 'top'} dense disablePadding sx={{ mb: 0.5 }}>
                    {group && <Typography variant="caption" color="textSecondary" component="li" sx={{ px: 1.75, fontWeight: 600 }}>{t(group)}</Typography>}
                    {ids.map(railItem)}
                  </List>
                ))}
              </Box>
              <List dense disablePadding>{railItem('settings')}</List>
            </Stack>
          )}
          <Box component="main" sx={{ flex: 1, minWidth: 0, bgcolor: 'background.default', borderRadius: 5, m: 1, mt: 0, border: 1, borderColor: 'divider', overflow: 'hidden' }}>
            {visited.map((id) => {
              const View = pages[id].view;
              return (
                <Box key={id} hidden={id !== page} sx={{ height: 1, animation: 'rise .28s cubic-bezier(0,0,0,1)' }}>
                  <Active.Provider value={id === page}><View /></Active.Provider>
                </Box>
              );
            })}
          </Box>
        </Stack>
      </Stack>
      <Snackbar
        key={toast?.n} open={!!toast} autoHideDuration={toast?.kind === 'error' ? 9000 : 4500} anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }}
        onClose={(_, why) => why !== 'clickaway' && setToast(null)}
      >
        <Alert severity={toast?.kind ?? 'info'} variant="filled" onClose={() => setToast(null)} sx={{ maxWidth: 560 }}>{toast?.text}</Alert>
      </Snackbar>
      <Dialog open={open} onClose={() => answer(false)} maxWidth="xs" fullWidth>
        <DialogTitle>{question?.title}</DialogTitle>
        <DialogContent>
          {question?.text && <Typography color="textSecondary">{question.text}</Typography>}
          {question?.items && (
            <Box component="ul" className="selectable" sx={{ typography: 'body2', bgcolor: 'background.muted', borderRadius: 3, p: 1.5, pl: 3.5, mt: 1.5, mb: 0, maxHeight: 180, overflowY: 'auto', wordBreak: 'break-all' }}>
              {question.items.slice(0, 50).map((i) => <li key={i}>{i}</li>)}
              {question.items.length > 50 && <li>{t('more_lines', { n: question.items.length - 50 })}</li>}
            </Box>
          )}
        </DialogContent>
        <DialogActions>
          <Button autoFocus onClick={() => answer(false)}>{t('cancel')}</Button>
          <Button variant="contained" color={question?.danger ? 'error' : 'primary'} onClick={() => answer(true)}>{question?.action}</Button>
        </DialogActions>
      </Dialog>
    </Context.Provider>
  );
}

export function App() {
  const [info, setInfo] = useState<Info>();
  const [error, setError] = useState('');
  useEffect(() => { api.info().then(setInfo, (e) => setError(JSON.stringify(e))); }, []);
  if (error) return <Alert severity="error">{error}</Alert>;
  return info ? <Shell info={info} initial={info.settings} /> : null;
}
