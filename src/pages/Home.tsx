import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';
import { Alert, Box, Button, ButtonBase, Checkbox, Chip, Collapse, IconButton, Stack, Typography } from '@mui/material';
import CheckIcon from '@mui/icons-material/CheckCircleRounded';
import ExpandIcon from '@mui/icons-material/ExpandMoreRounded';
import InfoIcon from '@mui/icons-material/InfoRounded';
import WarnIcon from '@mui/icons-material/ErrorRounded';
import { api } from '../api';
import type { Finding, Rule, RuleReport, SmartReport } from '../api';
import { useApp, useProgress } from '../app-context';
import { isKey } from '../i18n';
import { RuleList, usable } from '../rules';
import { AdminMark, Panel, Row } from '../ui';
import { bytes, cancelled, errorText, key, percent, reasonText, toggled } from '../util';

const stages = ['junk', 'privacy', 'startup', 'updates', 'system'] as const;
type Outcome = { good: string[]; bad: string[] };

/** The ring: blue is done or healthy, red is the scan sweep or the points still open. */
function Ring({ value, size, spin, children }: { value: number; size: number; spin?: boolean; children: ReactNode }) {
  const r = 46;
  const c = 2 * Math.PI * r;
  return (
    <Box sx={{ position: 'relative', width: size, height: size, flexShrink: 0 }}>
      <Box component="svg" viewBox="0 0 100 100" aria-hidden sx={{ width: 1, height: 1, transform: 'rotate(-90deg)' }}>
        <Box component="circle" cx="50" cy="50" r={r} sx={{ fill: 'none', strokeWidth: 5, stroke: (th) => (spin || value === 100 ? th.vars!.palette.tonal.main : th.vars!.palette.brandRed.main) }} />
        {value > 0 && (
          <Box component="circle" cx="50" cy="50" r={r} strokeDasharray={`${(value / 100) * c} ${c}`} sx={{ fill: 'none', strokeWidth: 5, strokeLinecap: value === 100 ? 'butt' : 'round', stroke: (th) => (spin ? th.vars!.palette.brandRed.main : th.vars!.palette.primary.main), transition: 'stroke-dasharray .5s cubic-bezier(.2,0,0,1)' }} />
        )}
      </Box>
      <Box sx={{ position: 'absolute', inset: 0, display: 'grid', placeItems: 'center' }}>{children}</Box>
    </Box>
  );
}

export function Home() {
  const { t, lang, go, fail } = useApp();
  const [phase, setPhase] = useState<'idle' | 'scanning' | 'result' | 'fixing' | 'done'>('idle');
  const [report, setReport] = useState<SmartReport>();
  const [rules, setRules] = useState<Rule[]>([]);
  const [open, setOpen] = useState('');
  const [junk, setJunk] = useState<ReadonlySet<string>>(new Set());
  const [tweaks, setTweaks] = useState<ReadonlySet<string>>(new Set());
  const [entries, setEntries] = useState<ReadonlySet<string>>(new Set());
  const [outcome, setOutcome] = useState<Outcome>({ good: [], bad: [] });
  const scanning = useProgress('scan', phase === 'scanning');
  const cleaning = useProgress('clean', phase === 'fixing');
  useEffect(() => { api.rules().then(setRules, fail); }, [fail]);

  const can = (r: RuleReport) => usable(r, rules.find((x) => x.id === r.id));
  const scan = async () => {
    setPhase('scanning');
    setOpen('');
    try {
      const r = await api.smartScan();
      setReport(r);
      // The one-click selection never leads to an administrator prompt; those steps are opt-in.
      setJunk(new Set(r.junk.reports.filter((x) => can(x) && !rules.find((y) => y.id === x.id)?.admin).map((x) => x.id)));
      setTweaks(new Set(r.privacy.filter((x) => x.recommended && x.available && !x.applied && !x.admin).map((x) => x.id)));
      setEntries(new Set(r.startup.filter((x) => x.missing && x.enabled && !x.admin).map((x) => x.id)));
      setPhase('result');
    } catch (e) {
      if (!cancelled(e)) fail(e);
      setPhase(report ? 'result' : 'idle');
    }
  };

  const openTweaks = report?.privacy.filter((x) => x.recommended && x.available && !x.applied) ?? [];
  const missing = report?.startup.filter((x) => x.missing && x.enabled) ?? [];
  const junkRules = rules.filter((r) => report?.junk.reports.some((x) => x.id === r.id));
  const junkSize = report?.junk.reports.filter((r) => junk.has(r.id)).reduce((n, r) => n + r.bytes, 0) ?? 0;
  const needsAdmin = junkRules.some((r) => r.admin && junk.has(r.id)) || openTweaks.some((x) => x.admin && tweaks.has(x.id)) || missing.some((x) => x.admin && entries.has(x.id));
  const nothing = junk.size + tweaks.size + entries.size === 0;

  const fix = async () => {
    if (!report) return;
    setPhase('fixing');
    const out: Outcome = { good: [], bad: [] };
    if (junk.size) {
      try {
        const r = await api.clean([...junk], report.junk.time);
        if (r.bytes || r.files) out.good.push(t('home.done.junk', { size: bytes(r.bytes, lang) }));
        for (const [id, why] of r.not_run) out.bad.push(`${rules.find((x) => x.id === id)?.name[lang] ?? id}: ${reasonText(why, t)}`);
      } catch (e) { out.bad.push(`${t('find.junk')}: ${errorText(e, t)}`); }
    }
    let off = 0;
    for (const item of missing.filter((x) => entries.has(x.id))) {
      try { await api.setStartup(item.id, false); off++; } catch (e) { out.bad.push(`${item.name}: ${errorText(e, t)}`); }
    }
    if (off) out.good.push(t('home.done.startup', { n: off }));
    if (tweaks.size) {
      try {
        const failed = await api.applyTweaks([...tweaks]);
        if (tweaks.size > failed.length) out.good.push(t('home.done.privacy', { n: tweaks.size - failed.length }));
        for (const [id, e] of failed) out.bad.push(`${t(key(`tweak.${id}`))}: ${errorText(e, t)}`);
      } catch (e) { out.bad.push(`${t('find.privacy')}: ${errorText(e, t)}`); }
    }
    setOutcome(out);
    setPhase('done');
  };

  if (phase === 'idle' || phase === 'scanning') {
    const busy = phase === 'scanning';
    const at = busy ? stages.indexOf(scanning?.message as (typeof stages)[number]) : -1;
    return (
      <Stack sx={{ height: 1, alignItems: 'center', justifyContent: 'center', gap: 4, p: 3, overflowY: 'auto' }}>
        <Ring value={busy ? Math.max(4, scanning?.percent ?? 0) : 100} size={220} spin={busy}>
          <ButtonBase
            onClick={busy ? () => api.cancel('scan') : scan}
            sx={{ width: '76%', height: '76%', borderRadius: '50%', flexDirection: 'column', bgcolor: busy ? 'tonal.main' : 'primary.main', color: busy ? 'tonal.text' : 'primary.contrastText', transition: 'transform .2s, background-color .3s', '&:hover': { transform: 'scale(1.03)' }, '&:active': { transform: 'scale(.98)' } }}
          >
            <Typography component="span" sx={{ fontSize: busy ? '1.5rem' : '1.75rem', fontWeight: 700 }}>{busy ? percent(scanning?.percent ?? 0, lang) : t('home.scan')}</Typography>
            {busy && <Typography component="span" variant="body2">{t('stop')}</Typography>}
          </ButtonBase>
        </Ring>
        <Box sx={{ textAlign: 'center' }} role="status">
          <Typography variant="h4" component="h1">{t(busy ? 'home.scanning' : 'home.title')}</Typography>
          <Typography color="textSecondary" sx={{ mt: 0.75 }}>{t('home.about')}</Typography>
        </Box>
        <Stack component="ul" direction="row" sx={{ gap: 3, flexWrap: 'wrap', justifyContent: 'center', p: 0, m: 0, listStyle: 'none' }}>
          {stages.map((s, i) => (
            <Stack key={s} component="li" direction="row" sx={{ gap: 0.75, alignItems: 'center', color: busy && i === at ? 'text.primary' : 'text.secondary', fontWeight: busy && i === at ? 650 : 400, typography: 'body2' }}>
              <CheckIcon sx={{ fontSize: 18, color: busy && i < at ? 'primary.main' : 'divider', transition: 'color .3s' }} />
              {t(`stage.${s}`)}
            </Stack>
          ))}
        </Stack>
      </Stack>
    );
  }

  if (phase === 'fixing') {
    const step = cleaning?.message ? rules.find((r) => r.id === cleaning.message)?.name[lang] : undefined;
    return (
      <Stack role="status" sx={{ height: 1, alignItems: 'center', justifyContent: 'center', gap: 3, p: 3 }}>
        <Ring value={Math.min(100, junkSize ? ((cleaning?.bytes ?? 0) / junkSize) * 100 : 60)} size={200} spin>
          <Typography variant="h5" component="p">{bytes(cleaning?.bytes ?? 0, lang)}</Typography>
        </Ring>
        <Typography variant="h4" component="h1">{t('home.fixing')}</Typography>
        <Typography color="textSecondary" sx={{ minHeight: 21 }}>{step ?? ''}</Typography>
        <Button variant="outlined" onClick={() => api.cancel('clean')}>{t('stop')}</Button>
      </Stack>
    );
  }

  if (phase === 'done') {
    return (
      <Stack sx={{ height: 1, alignItems: 'center', justifyContent: 'center', gap: 2.5, p: 3, overflowY: 'auto' }}>
        <CheckIcon sx={{ fontSize: 72, color: 'primary.main' }} />
        <Typography variant="h4" component="h1">{t('home.done')}</Typography>
        <Box sx={{ textAlign: 'center' }}>
          {outcome.good.map((g) => <Typography key={g} variant="h6" component="p">{g}</Typography>)}
          {!outcome.good.length && !outcome.bad.length && <Typography color="textSecondary">{t('home.nothing')}</Typography>}
        </Box>
        {outcome.bad.length > 0 && (
          <Alert severity="warning" sx={{ maxWidth: 620 }}>
            {outcome.bad.map((b) => <Typography key={b} variant="body2">{b}</Typography>)}
          </Alert>
        )}
        <Stack direction="row" sx={{ gap: 1 }}>
          <Button variant="outlined" onClick={() => go('history')}>{t('home.see_history')}</Button>
          <Button variant="contained" onClick={scan}>{t('home.rescan')}</Button>
        </Stack>
      </Stack>
    );
  }

  const { score, findings } = report!;
  const links: Record<string, () => void> = {
    updates: () => go('updates'),
    startup: () => go('startup'),
    disk: () => go('disk'),
    antivirus: () => void api.openPage('security').catch(fail),
    firewall: () => void api.openPage('security').catch(fail),
    reboot: () => void api.openPage('windows_update').catch(fail),
  };
  const picks: Record<string, { on: number; all: number; set: (on: boolean) => void; body: ReactNode }> = {
    junk: {
      on: junk.size, all: report!.junk.reports.filter(can).length,
      set: (on) => setJunk(new Set(on ? report!.junk.reports.filter(can).map((r) => r.id) : [])),
      body: <RuleList rules={junkRules} scan={report!.junk} selected={junk} onSelect={setJunk} />,
    },
    privacy: {
      on: tweaks.size, all: openTweaks.length,
      set: (on) => setTweaks(new Set(on ? openTweaks.map((x) => x.id) : [])),
      body: (
        <Panel>
          {openTweaks.map((x) => (
            <Row key={x.id} title={t(key(`tweak.${x.id}`))} about={t(key(`tweak.${x.id}.about`))} badges={x.admin && <AdminMark />}
              lead={<Checkbox checked={tweaks.has(x.id)} onChange={(e) => setTweaks(toggled(tweaks, x.id, e.target.checked))} slotProps={{ input: { 'aria-label': t(key(`tweak.${x.id}`)) } }} />} />
          ))}
        </Panel>
      ),
    },
    startup_missing: {
      on: entries.size, all: missing.length,
      set: (on) => setEntries(new Set(on ? missing.map((x) => x.id) : [])),
      body: (
        <Panel>
          {missing.map((x) => (
            <Row key={x.id} title={x.name} about={x.command} badges={x.admin && <AdminMark />}
              lead={<Checkbox checked={entries.has(x.id)} onChange={(e) => setEntries(toggled(entries, x.id, e.target.checked))} slotProps={{ input: { 'aria-label': x.name } }} />} />
          ))}
        </Panel>
      ),
    },
  };

  const line = (f: Finding) => {
    // A little junk costs no points, but it is still listed: nothing is fixed that is not shown here.
    const pick = picks[f.id]?.all ? picks[f.id] : undefined;
    const bad = f.severity !== 'good' || !!pick;
    const text = `find.${f.id}.${bad ? 'bad' : 'good'}`;
    const title = isKey(`find.${f.id}`) ? t(key(`find.${f.id}`)) : f.id;
    const Icon = !bad ? CheckIcon : f.severity === 'warning' ? WarnIcon : InfoIcon;
    return (
      <Box key={f.id} sx={{ '&:not(:last-of-type)': { borderBottom: 1, borderColor: 'divider' } }}>
        <Row
          title={title} about={t(key(text), { n: f.count, size: bytes(f.bytes, lang) })}
          badges={f.points > 0 && <Chip size="small" variant="outlined" label={t('home.points', { n: f.points })} />}
          lead={pick
            ? <Checkbox disabled={!pick.all} checked={pick.on > 0 && pick.on === pick.all} indeterminate={pick.on > 0 && pick.on < pick.all} onChange={() => pick.set(pick.on < pick.all)} slotProps={{ input: { 'aria-label': title } }} />
            : <Box sx={{ width: 38, display: 'grid', placeItems: 'center' }}><Icon sx={{ fontSize: 20, color: !bad ? 'success.main' : f.severity === 'warning' ? 'warning.main' : 'text.secondary' }} /></Box>}
          control={pick
            ? <IconButton aria-label={title} aria-expanded={open === f.id} onClick={() => setOpen(open === f.id ? '' : f.id)}><ExpandIcon sx={{ transform: open === f.id ? 'rotate(180deg)' : 'none', transition: 'transform .2s' }} /></IconButton>
            : bad && links[f.id] && <Button size="small" variant="outlined" onClick={links[f.id]}>{t('open')}</Button>}
        />
        {pick && <Collapse in={open === f.id} unmountOnExit><Box sx={{ p: 2, pt: 0.5 }}>{pick.body}</Box></Collapse>}
      </Box>
    );
  };
  const order = [...findings].sort((a, b) => b.points - a.points);

  return (
    <Stack sx={{ height: 1 }}>
      <Stack sx={{ flex: 1, minHeight: 0, overflowY: 'auto', p: 3, gap: 2.5 }}>
        <Stack direction="row" sx={{ gap: 3, alignItems: 'center' }}>
          <Ring value={score} size={112}>
            <Box sx={{ textAlign: 'center' }}>
              <Typography sx={{ fontSize: '1.75rem', fontWeight: 700, lineHeight: 1 }}>{score}</Typography>
              <Typography variant="caption" color="textSecondary">/ 100</Typography>
            </Box>
          </Ring>
          <Box>
            <Typography variant="h4" component="h1">{t(score >= 90 ? 'home.state.good' : score >= 70 ? 'home.state.advice' : 'home.state.care')}</Typography>
            <Typography color="textSecondary" sx={{ mt: 0.5 }}>{t('home.score')}: {score}. {t('home.score_about')}</Typography>
          </Box>
        </Stack>
        <Panel sx={{ flexShrink: 0 }}>{order.map(line)}</Panel>
      </Stack>
      <Stack direction="row" sx={{ alignItems: 'center', justifyContent: 'space-between', gap: 2, px: 3, py: 1.5, borderTop: 1, borderColor: 'divider' }}>
        <Typography color="textSecondary">{needsAdmin && <><AdminMark /> {t('home.uac')}</>}</Typography>
        <Stack direction="row" sx={{ gap: 1 }}>
          <Button variant="outlined" onClick={scan}>{t('home.rescan')}</Button>
          <Button variant="contained" disabled={nothing} onClick={fix}>{t('home.fix')}{junkSize > 0 && ` (${bytes(junkSize, lang)})`}</Button>
        </Stack>
      </Stack>
    </Stack>
  );
}
