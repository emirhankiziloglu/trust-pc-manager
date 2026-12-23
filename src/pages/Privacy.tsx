import { Button, Chip, Switch, Typography } from '@mui/material';
import { api } from '../api';
import type { Tweak } from '../api';
import { useApp, useLoad, useWork } from '../app-context';
import { AdminMark, Failed, Loading, Page, Panel, Row, Section } from '../ui';
import { errorText, key } from '../util';

export function Privacy() {
  const { t, toast, fail } = useApp();
  const { data, error, reload } = useLoad(api.tweaks);
  const { busy, run } = useWork();
  const apply = (ids: string[]) => run(ids.join(), async () => {
    const failed = await api.applyTweaks(ids);
    if (failed[0]) toast(`${t(key(`tweak.${failed[0][0]}`))}: ${errorText(failed[0][1], t)}`, 'error');
    else if (ids.length > 1) toast(t('priv.done', { n: ids.length }));
    await reload();
  });
  const set = (x: Tweak, on: boolean) => on ? apply([x.id]) : run(x.id, async () => { await api.revertTweak(x.id).catch(fail); await reload(); });
  const open = data?.filter((x) => x.recommended && x.available && !x.applied) ?? [];
  return (
    <Page
      title={t('nav.privacy')} about={t('priv.about')} scroll
      actions={data && <Button variant="contained" disabled={!open.length || !!busy} onClick={() => apply(open.map((x) => x.id))}>{open.length ? t('priv.apply', { n: open.length }) : t('priv.all_good')}</Button>}
    >
      {error ? <Failed error={error} retry={reload} /> : !data ? <Loading /> : [...new Set(data.map((x) => x.group))].map((g) => (
        <Section key={g} title={t(key(`priv.${g}`))}>
          <Panel>
            {data.filter((x) => x.group === g).map((x) => (
              <Row
                key={x.id} title={t(key(`tweak.${x.id}`))} about={t(key(`tweak.${x.id}.about`))}
                badges={<>{x.admin && <AdminMark />}{!x.recommended && <Chip size="small" variant="outlined" label={t('priv.optional')} />}</>}
                control={x.available
                  ? <Switch checked={x.applied} disabled={busy !== null} onChange={(e) => set(x, e.target.checked)} slotProps={{ input: { 'aria-label': t(key(`tweak.${x.id}`)) } }} />
                  : <Typography variant="body2" color="textSecondary">{t('priv.na')}</Typography>}
              />
            ))}
          </Panel>
        </Section>
      ))}
    </Page>
  );
}
