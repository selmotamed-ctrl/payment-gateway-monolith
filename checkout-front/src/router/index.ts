import { createRouter, createWebHistory } from "vue-router";

const router = createRouter({
    history: createWebHistory(import.meta.env.BASE_URL),
    routes: [
        {
            path: "/",
            name: "Home",
            redirect: { name: "NotFound" },
        },
        {
            // The checkout edge redirects hosted-return traffic here
            // (`CHECKOUT_FRONT_STATUS_PATH`). Must be declared before `/pay/:linkKey`
            // so "status" is not parsed as a link key.
            path: "/pay/status",
            name: "PayStatus",
            component: () => import("@/pages/pay/status/index"),
        },
        {
            path: "/pay/:linkKey",
            name: "Pay",
            component: () => import("@/pages/pay/[linkKey]/index"),
        },
        {
            path: "/verify/certificate/:publicId",
            name: "VerifyCertificate",
            component: () => import("@/pages/public/verify-certificate/index"),
        },
        {
            path: "/:pathMatch(.*)*",
            name: "NotFound",
            component: () => import("@/pages/public/not-found/index"),
        },
    ],
});

router.onError((err, to) => {
    if (err?.message?.includes?.("Failed to fetch dynamically imported module")) {
        if (!localStorage.getItem("vuetify:dynamic-reload")) {
            localStorage.setItem("vuetify:dynamic-reload", "true");
            location.assign(to.fullPath);
        } else {
            console.error("Dynamic import error, reloading page did not fix it", err);
        }
    } else {
        console.error(err);
    }
});

router.isReady().then(() => {
    localStorage.removeItem("vuetify:dynamic-reload");
});

export default router;
