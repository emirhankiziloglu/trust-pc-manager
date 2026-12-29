import { Box, ButtonBase, Typography } from '@mui/material';
import { pageIcon } from '../App';
import { useApp } from '../app-context';
import { Page, Section } from '../ui';

const groups = [
  ['group.daily', ['windows', 'install', 'screenshot', 'colors', 'passwords']],
  ['group.clean', ['cleaner', 'disk', 'dupes', 'dev']],
  ['group.speed', ['startup', 'monitor', 'services']],
  ['group.protect', ['privacy', 'repair', 'schedule', 'history']],
] as const;

export function Toolbox() {
  const { t, go } = useApp();
  return (
    <Page title={t('nav.toolbox')} about={t('box.about')} scroll>
      {groups.map(([g, ids]) => (
        <Section key={g} title={t(g)}>
          <Box sx={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(230px, 1fr))', gap: 1.5 }}>
            {ids.map((id) => {
              const Icon = pageIcon(id);
              return (
                <ButtonBase key={id} onClick={() => go(id)} sx={{ justifyContent: 'flex-start', textAlign: 'left', gap: 1.5, p: 2, border: 1, borderColor: 'divider', borderRadius: 4, bgcolor: 'background.paper', transition: 'background-color .2s', '&:hover': { bgcolor: 'tonal.main' } }}>
                  <Icon sx={{ fontSize: 28, color: 'primary.main' }} />
                  <Box sx={{ minWidth: 0 }}>
                    <Typography variant="subtitle2">{t(`nav.${id}`)}</Typography>
                    <Typography variant="body2" color="textSecondary">{t(`box.${id}`)}</Typography>
                  </Box>
                </ButtonBase>
              );
            })}
          </Box>
        </Section>
      ))}
    </Page>
  );
}
