import { AppBar, Box, Button, Container, CssBaseline, Toolbar } from "@mui/material";
import { ThemeProvider, createTheme } from "@mui/material/styles";
import { createContext, useContext } from "react";
import { Navigate, Link as RouterLink, Route, Routes } from "react-router-dom";

import type { Api } from "./api.ts";
import type { Screen } from "./modules.ts";

const theme = createTheme();

const ApiContext = createContext<Api | undefined>(undefined);

// The server the screens reach, as the shell was handed it.
export function useApi(): Api {
  const api = useContext(ApiContext);
  if (api === undefined) {
    throw new Error("useApi outside the App");
  }
  return api;
}

export function App({ api, screens }: { api: Api; screens: Screen[] }) {
  const home = screens.find((screen) => screen.home) ?? screens[0];
  const linked = screens.filter((screen) => screen.label !== undefined);
  return (
    <ThemeProvider theme={theme}>
      <CssBaseline />
      <ApiContext value={api}>
        {linked.length > 0 && (
          <AppBar position="static">
            <Toolbar component="nav">
              <Box sx={{ display: "flex", gap: 1 }}>
                {linked.map((screen) => (
                  <Button key={screen.path} color="inherit" component={RouterLink} to={screen.path}>
                    {screen.label}
                  </Button>
                ))}
              </Box>
            </Toolbar>
          </AppBar>
        )}
        <Container component="main" sx={{ py: 3 }}>
          <Routes>
            {screens.map(({ path, Component }) => (
              <Route key={path} path={path} element={<Component />} />
            ))}
            {home !== undefined && <Route path="*" element={<Navigate to={home.path} replace />} />}
          </Routes>
        </Container>
      </ApiContext>
    </ThemeProvider>
  );
}
