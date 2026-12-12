import { fileURLToPath, URL } from "node:url";
import { defineConfig, loadEnv } from "vite";
import vueJsx from "vue-jsx/vite";

export default ({ mode }: any) => {
    process.env = { ...process.env, ...loadEnv(mode, process.cwd()) };
    return defineConfig({
        plugins: [
            vueJsx({ vapor: true }),
        ],
        build: {
            assetsInlineLimit: 0,
            reportCompressedSize: mode !== "fast",
            sourcemap: false,
        },
        optimizeDeps: { exclude: ["vue-router"] },
        define: { "process.env": {} },
        resolve: {
            dedupe: ["vue", "@vue/runtime-vapor", "@vue/runtime-dom", "vue-router", "vue-i18n"],
            alias: {
                "@": fileURLToPath(new URL("./src", import.meta.url)),
                "vue-i18n": fileURLToPath(new URL("./node_modules/vue-i18n/dist/vue-i18n.mjs", import.meta.url)),
                "@pg/ui": fileURLToPath(new URL("../packages/ui/src", import.meta.url)),
                "pagedjs-polyfill": fileURLToPath(
                    new URL("./node_modules/pagedjs/dist/paged.polyfill.min.js", import.meta.url),
                ),
            },
        },
        server: {
            proxy: { "/api": { target: process.env.VITE_API_URL || "http://localhost:4101", changeOrigin: true } },
            port: 5101,
            allowedHosts: [String(process.env.VITE_MY_TAILSCALE)],
        },
        css: { preprocessorOptions: { sass: { api: "modern-compiler" }, scss: { api: "modern-compiler" } } as any },
    });
};
