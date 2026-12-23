import { useState } from 'react';
import { Alert, Box, Button, Typography } from '@mui/material';
import { api } from '../api';
import type { RepairReport, Tool } from '../api';
import { useApp, useWork } from '../app-context';
import { AdminMark, Page, Panel, Row, Section, Working } from '../ui';

const groups: ['rep.check' | 'rep.fix', Tool[]][] = [
  ['rep.check', ['dism_check', 'dism_scan', 'chkdsk_scan']],
  ['rep.fix', ['dism_restore', 'sfc', 'component_cleanup', 'flush_dns', 'winsock_reset']],
];

export function Repair() {
  const { t, toast } = useApp();
  const { busy, run } = useWork();
  const [result, setResult] = useState<{ tool: Tool; report: RepairReport }>();
  const start = (tool: Tool) => run(tool, async () => { setResult(undefined); setResult({ tool, report: await api.repair(tool) }); });
  if (busy && busy !== 'point') {
    return <Page title={t('nav.repair')} about={t('rep.about')}><Working job="repair" title={t(`tool.${busy as Tool}`)} text={t('rep.stop_note')} /></Page>;
  }
  return (
    <Page title={t('nav.repair')} about={t('rep.about')} scroll>
      {result && (
        <Alert severity={result.report.ok ? 'success' : 'warning'} sx={{ alignItems: 'flex-start', '& .MuiAlert-message': { flex: 1, minWidth: 0 } }}>
          <Typography variant="subtitle2">{t(`tool.${result.tool}`)}: {result.report.ok ? t('rep.ok') : t('rep.bad', { n: result.report.code })}</Typography>
          {result.report.reboot && <Typography variant="body2">{t('rep.reboot')}</Typography>}
          {result.report.lines.length > 0 && (
            <Box component="pre" aria-label={t('rep.output')} className="selectable" sx={{ fontFamily: '"Cascadia Mono", Consolas, monospace', fontSize: 12, whiteSpace: 'pre-wrap', maxHeight: 200, overflowY: 'auto', mt: 1, mb: 0 }}>{result.report.lines.join('\n')}</Box>
          )}
        </Alert>
      )}
      <Panel sx={{ flexShrink: 0 }}>
        <Row title={t('rep.point')} about={t('rep.point_about')} badges={<AdminMark />} control={<Button size="small" variant="outlined" disabled={!!busy} loading={busy === 'point'} onClick={() => run('point', async () => { await api.restorePoint(); toast(t('rep.point_done')); })}>{t('rep.point_run')}</Button>} />
      </Panel>
      {groups.map(([g, tools]) => (
        <Section key={g} title={t(g)}>
          <Panel>
            {tools.map((tool) => (
              <Row key={tool} title={t(`tool.${tool}`)} about={t(`tool.${tool}.about`)} badges={<AdminMark />} control={<Button size="small" variant="outlined" disabled={!!busy} onClick={() => start(tool)}>{t('rep.run')}</Button>} />
            ))}
          </Panel>
        </Section>
      ))}
    </Page>
  );
}
