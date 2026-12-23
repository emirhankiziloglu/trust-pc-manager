import { useState } from 'react';
import { Button, Checkbox, Chip, MenuItem, Stack, TextField, Tooltip, Typography } from '@mui/material';
import CopyIcon from '@mui/icons-material/FileCopyRounded';
import CheckIcon from '@mui/icons-material/CheckCircleRounded';
import { api } from '../api';
import type { Group } from '../api';
import { useApp, useWork } from '../app-context';
import { Empty, Page, Panel, Reveal, Row, SelectionBar, Working, pickFolder } from '../ui';
import { bytes, date, pickDuplicates, toggled } from '../util';

const MB = 1024 * 1024;

export function Duplicates() {
  const { t, lang, ask, toast } = useApp();
  const { busy, run } = useWork();
  const [roots, setRoots] = useState<string[]>([]);
  const [min, setMin] = useState(MB);
  const [groups, setGroups] = useState<Group[]>();
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [shown, setShown] = useState(40);

  const add = async () => {
    const p = await pickFolder(t('dup.folders'));
    if (p && !roots.includes(p)) setRoots([...roots, p]);
  };
  const find = () => run('find', async () => {
    setGroups(await api.findDupes(roots, min));
    setSelected(new Set()); setShown(40);
  });
  const waste = groups?.reduce((n, g) => n + g.size * (g.files.length - 1), 0) ?? 0;
  const size = groups?.reduce((n, g) => n + g.size * g.files.filter((f) => selected.has(f.path)).length, 0) ?? 0;
  const remove = async () => {
    const paths = [...selected];
    if (!(await ask({ title: t('disk.recycle_ask', { n: paths.length }), text: t('disk.recycle_text', { size: bytes(size, lang) }), items: paths, action: t('disk.recycle') }))) return;
    await run('remove', async () => {
      const r = await api.removeDupes(paths);
      const gone = new Set(r.recycled);
      setGroups(groups?.map((g) => ({ ...g, files: g.files.filter((f) => !gone.has(f.path)) })).filter((g) => g.files.length > 1));
      setSelected(new Set());
      toast(`${t('disk.recycled', { n: gone.size })}${r.not_run.length ? ` ${t('problems', { n: r.not_run.length })}` : ''}`, r.not_run.length ? 'info' : 'success');
    });
  };

  return (
    <Page
      title={t('nav.dupes')} about={t('dup.about')}
      actions={<Button variant={groups?.length ? 'outlined' : 'contained'} disabled={!roots.length || !!busy} onClick={find}>{t('dup.find')}</Button>}
    >
      <Stack direction="row" sx={{ alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
        {roots.map((r) => <Chip key={r} label={r} disabled={!!busy} onDelete={() => setRoots(roots.filter((x) => x !== r))} />)}
        <Button size="small" variant="outlined" disabled={!!busy} onClick={add}>{t('pick_folder')}</Button>
        <TextField select label={t('dup.min')} value={min} disabled={!!busy} onChange={(e) => setMin(Number(e.target.value))} sx={{ width: 150, ml: 'auto' }}>
          {[1024, 100 * 1024, MB, 10 * MB, 100 * MB].map((v) => <MenuItem key={v} value={v}>{bytes(v, lang)}</MenuItem>)}
        </TextField>
      </Stack>
      {busy === 'find' ? <Working job="dupes" title={t('dup.finding')} />
        : !groups ? <Empty icon={<CopyIcon />} title={t('dup.start')} text={t('dup.start_text')} action={!roots.length && <Button variant="contained" onClick={add}>{t('pick_folder')}</Button>} />
        : !groups.length ? <Empty icon={<CheckIcon />} title={t('dup.none')} text={t('dup.none_text')} />
        : (
          <>
            <Stack direction="row" sx={{ alignItems: 'center', gap: 1 }}>
              <Typography variant="h6" component="h2" sx={{ flex: 1 }}>{t('dup.waste', { n: groups.length, size: bytes(waste, lang) })}</Typography>
              <Button size="small" onClick={() => setSelected(pickDuplicates(groups, 'newest'))}>{t('dup.keep_new')}</Button>
              <Button size="small" onClick={() => setSelected(pickDuplicates(groups, 'oldest'))}>{t('dup.keep_old')}</Button>
              <Button size="small" disabled={!selected.size} onClick={() => setSelected(new Set())}>{t('dup.clear')}</Button>
            </Stack>
            <Stack sx={{ flex: 1, minHeight: 0, overflowY: 'auto', gap: 1.5 }}>
              {groups.slice(0, shown).map((g) => {
                const left = g.files.filter((f) => !selected.has(f.path)).length;
                return (
                  <Panel key={g.id} sx={{ flexShrink: 0 }}>
                    <Typography variant="subtitle2" sx={{ px: 2, py: 1, bgcolor: 'background.muted', borderBottom: 1, borderColor: 'divider' }}>{t('dup.group', { n: g.files.length, size: bytes(g.size, lang) })}</Typography>
                    {g.files.map((f) => {
                      const last = left === 1 && !selected.has(f.path);
                      return (
                        <Row
                          key={f.path} title={f.path.split('\\').at(-1)} about={<span style={{ wordBreak: 'break-all' }}>{f.path}</span>}
                          lead={
                            <Tooltip title={last ? t('dup.keep_one') : ''}><span>
                              <Checkbox disabled={last} checked={selected.has(f.path)} onChange={(e) => setSelected(toggled(selected, f.path, e.target.checked))} slotProps={{ input: { 'aria-label': f.path } }} />
                            </span></Tooltip>
                          }
                          control={<><Typography variant="body2" color="textSecondary">{date(f.modified, lang)}</Typography><Reveal path={f.path} /></>}
                        />
                      );
                    })}
                  </Panel>
                );
              })}
              {groups.length > shown && <Button onClick={() => setShown(shown + 80)} sx={{ alignSelf: 'center', flexShrink: 0 }}>{t('dup.more', { n: groups.length - shown })}</Button>}
            </Stack>
            <SelectionBar text={`${t('selected', { n: selected.size })}${size ? ` · ${bytes(size, lang)}` : ''}`}>
              <Button variant="contained" disabled={!selected.size || !!busy} onClick={remove}>{t('disk.recycle')}</Button>
            </SelectionBar>
          </>
        )}
    </Page>
  );
}
