import { createFileRoute, Outlet } from "@tanstack/react-router";
import { isAuthenticated, useAuthStore } from "../auth";
import { initLogin } from "../network/idp";

export const Route = createFileRoute("/__auth")({
  component: Component,
  beforeLoad: async () => {
    const auth = useAuthStore.getState();

    if (!isAuthenticated(auth.token)) {
      await initLogin();
    }
  },
});

function Component() {
  return <Outlet />;
}
