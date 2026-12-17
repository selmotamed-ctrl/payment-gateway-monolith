import { createRouter, createWebHistory } from "vue-router";
import { isAuthenticated } from "@/utils/api";

const routes = [
  { path: "/", redirect: "/dashboard" },
  { path: "/login", name: "login", component: () => import("@/pages/login/index") },
  { path: "/dashboard", name: "dashboard", component: () => import("@/pages/dashboard/index") },
  { path: "/providers", name: "providers", component: () => import("@/pages/providers/index") },
  { path: "/providers/:code", name: "provider-detail", component: () => import("@/pages/providers/[code]") },
  { path: "/merchants", name: "merchants", component: () => import("@/pages/merchants/index") },
  { path: "/transactions", name: "transactions", component: () => import("@/pages/transactions/index") },
  { path: "/accounts", name: "accounts", component: () => import("@/pages/accounts/index") },
  { path: "/scenarios", name: "scenarios", component: () => import("@/pages/scenarios/index") },
  { path: "/chaos-matrix", redirect: "/scenarios" },
  { path: "/webhooks", name: "webhooks", component: () => import("@/pages/webhooks/index") },
  { path: "/statements", name: "statements", component: () => import("@/pages/statements/index") },
  { path: "/diagnostics", name: "diagnostics", component: () => import("@/pages/diagnostics/index") },
  { path: "/help", name: "help", component: () => import("@/pages/help/index") },
  { path: "/hosted/redirect/:sessionId", name: "hosted-redirect", component: () => import("@/pages/hosted/redirect/[sessionId]") },
  { path: "/hosted/widget-frame", name: "hosted-widget", component: () => import("@/pages/hosted/widget-frame") },
  { path: "/:pathMatch(.*)*", redirect: "/dashboard" },
];

const router = createRouter({
  history: createWebHistory(),
  routes,
});

router.beforeEach((to) => {
  const publicRoute = to.path.startsWith("/hosted/") || to.path === "/login";
  if (!publicRoute && !isAuthenticated()) {
    return { path: "/login", query: { redirect: to.fullPath } };
  }
  return true;
});

export default router;
