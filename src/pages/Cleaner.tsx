import { useEffect, useState } from 'react';
import { Alert, Button, Stack } from '@mui/material';
import { api } from '../api';
import type { CleanReport, Rule, Scan } from '../api';
import { useApp, useWork } from '../app-context';
import { CleanResult, RuleList, useCleanQuestion, usable } from '../rules';
import { Page, Working } from '../ui';
import { bytes } from '../util';

/** Scan and clean a set of rules; the developer page uses it for its own group. */
export function useCleaner(mine: (r: Rule) => boolean) {
  const { fail } = useApp();
  const question = useCleanQuestion();
  const { busy, run } = useWork();
  const [rules, setRules] = useState<Rule[]>([]);
  const [scan, setScan] = useState<Scan>();
  const [result, setResult] = useState<CleanReport>();
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => {
    api.rules().then((all) => {
      const own = all.filter(mine);
      setRules(own);
      setSelected(new Set(own.filter((r) => r.default).map((r) => r.id)));
    }, fail);
    // `mine` is a constant filter of the page.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fail]);
  const ids = scan ? scan.reports.filter((r) => selected.has(r.id) && usable(r, rules.find((x) => x.id === r.id))).map((r) => r.id) : [];
  const size = scan?.reports.filter((r) => ids.includes(r.id)).reduce((n, r) => n + r.bytes, 0) ?? 0;
  const doScan = () => run('junk', async () => { setScan(await api.junkScan(rules.map((r) => r.id))); setResult(undefined); });
  const doClean = async () => {
    if (!scan || !(await question(ids, size, rules))) return;
    await run('clean', async () => {
      setResult(await api.clean(ids, scan.time));
      setScan(undefined);
    });
  };
  return { rules, scan, result, selected, setSelected, busy, ids, size, doScan, doClean };
}

export function CleanerButtons({ c }: { c: ReturnType<typeof useCleaner> }) {
  const { t, lang } = useApp();
  return c.scan ? (
    <>
      <Button variant="outlined" disabled={!!c.busy} onClick={c.doScan}>{t('refresh')}</Button>
      <Button variant="contained" disabled={!!c.busy || !c.ids.length} onClick={c.doClean}>{t('clean.run', { size: bytes(c.size, lang) })}</Button>
    </>
  ) : (
    <Button variant="contained" disabled={!!c.busy || !c.rules.length} onClick={c.doScan}>{t('clean.scan')}</Button>
  );
}

export function CleanerBody({ c }: { c: ReturnType<typeof useCleaner> }) {
  const { t, lang } = useApp();
  if (c.busy) {
    return <Working key={c.busy} job={c.busy} title={t(c.busy === 'junk' ? 'clean.scanning' : 'clean.cleaning')} detail={(id) => c.rules.find((r) => r.id === id)?.name[lang] ?? ''} />;
  }
  return (
    <Stack sx={{ gap: 2 }}>
      {c.result && <Alert severity={c.result.not_run.length ? 'warning' : 'success'}><CleanResult report={c.result} rules={c.rules} /></Alert>}
      <RuleList rules={c.rules} scan={c.scan} selected={c.selected} onSelect={c.setSelected} />
    </Stack>
  );
}

const mine = (r: Rule) => r.group !== 'developer';

export function Cleaner() {
  const { t } = useApp();
  const c = useCleaner(mine);
  return <Page title={t('nav.cleaner')} about={t('clean.about')} scroll actions={<CleanerButtons c={c} />}><CleanerBody c={c} /></Page>;
}
