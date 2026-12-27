import { createRoot } from 'react-dom/client';
import { CssBaseline, GlobalStyles, ThemeProvider } from '@mui/material';
import { theme } from '../theme';
import { Overlay } from './Overlay';

// No StrictMode: it would ask for the picture twice, and it is handed over once.
createRoot(document.getElementById('root')!).render(
  <ThemeProvider theme={theme} defaultMode="system">
    <CssBaseline />
    {/* Not in shot.html: a style tag there makes the content security policy block all others. */}
    <GlobalStyles styles={{ body: { background: 'transparent !important' } }} />
    <Overlay />
  </ThemeProvider>,
);
