import { useState } from 'react';
import { Box, Button, Checkbox, Chip, Dialog, DialogActions, DialogContent, DialogTitle, Link, Stack, Typography } from '@mui/material';
import type { CleanReport, Rule, RuleReport, Scan } from './api';
import { useApp } from './app-context';
import { AdminMark, Panel, Reveal, Row } from './ui';
import { bytes, key, reasonText, toggled } from './util';

const groups = ['system', 'browser', 'apps', 'update', 'recycle', 'developer'];

/** Something to clean, or an administrator folder whose content only shows after approval. */
export const usable = (r: RuleReport | undefined, rule: Rule | undefined) =>
  !!r && !r.blocked_by && (r.files > 0 || r.bytes > 0 || (r.denied && !!rule?.admin));

/** Rules by group with, after a scan, what each one would delete. */
export function RuleList({ rules, scan, selected, onSelect }: { rules: Rule[]; scan?: Scan; selected: ReadonlySet<string>; onSelect: (s: Set<string>) => void }) {
  const { t, lang } = useApp();
  const [preview, setPreview] = useState<{ rule: Rule; report: RuleReport }>();
  const reports = new Map(scan?.reports.map((r) => [r.id, r]));
  const row = (rule: Rule) => {
    const r = reports.get(rule.id);
    const why = r?.blocked_by ? t('why.running', { d: r.blocked_by.replace(/\.exe$/i, '') }) : r?.denied && !rule.admin ? t('why.denied') : '';
    const off = !!scan && !usable(r, rule);
    return (
      <Row
        key={rule.id} title={rule.name[lang]} about={rule.about[lang]}
        lead={<Checkbox disabled={off} checked={selected.has(rule.id) && !off} onChange={(e) => onSelect(toggled(selected, rule.id, e.target.checked))} slotProps={{ input: { 'aria-label': rule.name[lang] } }} />}
        badges={<>{rule.admin && <AdminMark />}{rule.risk !== 'low' && <Chip size="small" color="warning" variant="outlined" label={t(rule.risk === 'high' ? 'risk.high' : 'risk.medium')} />}</>}
        control={scan && (
          <Box sx={{ textAlign: 'right' }}>
            <Typography variant="subtitle2" color={off ? 'textSecondary' : 'textPrimary'}>{r && (r.bytes || r.files) ? bytes(r.bytes, lang) : r?.blocked_by ? '–' : usable(r, rule) ? t('clean.after_admin') : t('clean.empty')}</Typography>
            {!!r?.sample.length && <Link component="button" type="button" variant="caption" underline="hover" onClick={() => setPreview({ rule, report: r })}>{t('files', { n: r.files })}</Link>}
            {why && <Typography variant="caption" color="warning" component="div">{why}</Typography>}
          </Box>
        )}
      />
    );
  };
  return (
    <Stack sx={{ gap: 2 }}>
      {groups.filter((g) => rules.some((r) => r.group === g)).map((g) => {
        const own = rules.filter((r) => r.group === g);
        const can = own.filter((r) => !scan || usable(reports.get(r.id), r));
        const on = can.filter((r) => selected.has(r.id)).length;
        const sum = own.reduce((n, r) => n + (reports.get(r.id)?.bytes ?? 0), 0);
        return (
          <Panel key={g}>
            <Stack direction="row" sx={{ alignItems: 'center', px: 2, minHeight: 44, gap: 1.5, bgcolor: 'background.muted', borderBottom: 1, borderColor: 'divider' }}>
              <Checkbox
                disabled={!can.length} checked={on > 0 && on === can.length} indeterminate={on > 0 && on < can.length} slotProps={{ input: { 'aria-label': t(key(`rules.${g}`)) } }}
                onChange={() => { let s = new Set(selected); for (const r of can) s = toggled(s, r.id, on < can.length); onSelect(s); }}
              />
              <Typography variant="h6" component="h2" sx={{ flex: 1 }}>{t(key(`rules.${g}`))}</Typography>
              {scan && <Typography variant="subtitle2">{bytes(sum, lang)}</Typography>}
            </Stack>
            {own.map(row)}
          </Panel>
        );
      })}
      <Dialog open={!!preview} onClose={() => setPreview(undefined)} maxWidth="md" fullWidth>
        <DialogTitle>{preview?.rule.name[lang]}</DialogTitle>
        <DialogContent>
          <Typography color="textSecondary" sx={{ mb: 1.5 }}>{t('clean.preview_about', { n: preview?.report.files ?? 0 })}</Typography>
          <Panel>
            {preview?.report.sample.map((f) => (
              <Row key={f.path} title={<Box component="span" className="selectable" sx={{ fontWeight: 400, wordBreak: 'break-all' }}>{f.path}</Box>} control={<><Typography variant="body2">{bytes(f.size, lang)}</Typography><Reveal path={f.path} /></>} />
            ))}
          </Panel>
        </DialogContent>
        <DialogActions><Button onClick={() => setPreview(undefined)}>{t('close')}</Button></DialogActions>
      </Dialog>
    </Stack>
  );
}

/** Asks before deleting, in the words that fit the current settings. */
export function useCleanQuestion() {
  const { t, lang, settings, ask } = useApp();
  return (ids: string[], size: number, rules: Rule[]) =>
    ask({
      title: t('clean.ask', { size: bytes(size, lang) }),
      text: `${t(settings.recycle_junk ? 'clean.ask_recycle' : 'clean.ask_text')}${ids.includes('recycle-bin') ? ` ${t('clean.ask_bin')}` : ''}`,
      items: rules.filter((r) => ids.includes(r.id)).map((r) => r.name[lang]),
      action: t('clean.run', { size: bytes(size, lang) }),
    });
}

export function CleanResult({ report, rules }: { report: CleanReport; rules: Rule[] }) {
  const { t, lang } = useApp();
  const name = (id: string) => rules.find((r) => r.id === id)?.name[lang] ?? id;
  return (
    <>
      <Typography>{t('clean.done', { size: bytes(report.bytes, lang), n: report.files })}</Typography>
      {report.skipped > 0 && <Typography variant="body2">{t('clean.skipped', { n: report.skipped })}</Typography>}
      {report.not_run.map(([id, why]) => <Typography key={id} variant="body2">{name(id)}: {reasonText(why, t)}</Typography>)}
    </>
  );
}
