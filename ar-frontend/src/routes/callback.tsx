import { useAuthStore } from "../auth";
import { baseAPIUrl } from "../network/fetch";
import { exchangeLogin } from "../pkce";
import { createFileRoute, redirect } from "@tanstack/react-router";
import { z } from "zod";

export const Route = createFileRoute("/callback")({
  validateSearch: z.object({ code: z.string(), state: z.string() }),
  beforeLoad: async ({ search }) => {
    const { token, to } = await exchangeLogin(
      baseAPIUrl,
      search.code,
      search.state,
    );
    useAuthStore.getState().setToken(token);
    throw redirect({ to, replace: true });
  },
  component: () => null,
});
