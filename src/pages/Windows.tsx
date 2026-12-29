import { Box, Button, Switch, Typography } from '@mui/material';
import OpenIcon from '@mui/icons-material/OpenInNewRounded';
import { api } from '../api';
import type { ControlPanel, Tweak } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { AdminMark, Failed, Loading, Page, Panel, Row, Section } from '../ui';
import dpiLogo from '../trustdpi.svg';
import { errorText, key } from '../util';

const panels: ControlPanel[] = ['network', 'sound', 'power', 'mouse', 'programs', 'system', 'time', 'printers', 'all'];

export function WindowsPage() {
  const { t, toast, fail } = useApp();
  const { data, error, reload } = useLoad(api.preferences);
  const { busy, run } = useWork();
  const set = (x: Tweak, on: boolean) => run(x.id, async () => {
    try {
      if (on) {
        const [failed] = await api.applyTweaks([x.id]);
        if (failed) toast(errorText(failed[1], t), 'error');
      } else {
        await api.revertTweak(x.id);
      }
    } finally {
      await reload();
    }
  });
  return (
    <Page title={t('nav.windows')} about={t('win_set.about')} scroll>
      <Panel sx={{ flexShrink: 0, bgcolor: 'tonal.main', borderColor: 'transparent' }}>
        <Row
          lead={<Box component="img" src={dpiLogo} alt="" sx={{ width: 40, height: 40, flexShrink: 0 }} />}
          title={t('win_set.dpi')} about={t('win_set.dpi_about')}
          control={<Button variant="contained" endIcon={<OpenIcon />} onClick={() => api.openPage('trustdpi').catch(fail)}>{t('win_set.dpi_get')}</Button>}
        />
      </Panel>
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : [...new Set(data.map((x) => x.group))].map((g) => (
        <Section key={g} title={t(key(`win_set.${g}`))}>
          <Panel>
            {data.filter((x) => x.group === g).map((x) => {
              const name = t(key(`tweak.${x.id}`));
              return (
                <Row
                  key={x.id} title={name} about={t(key(`tweak.${x.id}.about`))} badges={x.admin && <AdminMark />}
                  control={x.available
                    ? <Switch checked={x.applied} disabled={!!busy} slotProps={{ input: { 'aria-label': name } }} onChange={(_, on) => set(x, on)} />
                    : <Typography variant="body2" color="textSecondary">{t('priv.na')}</Typography>}
                />
              );
            })}
          </Panel>
        </Section>
      ))}
      <Section title={t('win_set.panels')} about={t('win_set.panels_about')}>
        <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 1 }}>
          {panels.map((p) => <Button key={p} variant="outlined" onClick={() => api.openPanel(p).catch(fail)}>{t(`panel.${p}`)}</Button>)}
        </Box>
      </Section>
    </Page>
  );
}
