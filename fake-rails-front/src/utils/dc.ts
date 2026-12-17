/**
 * Portal entry for the shared Vapor component factory.
 *
 * This used to be a copy of `@pg/ui`'s `dc`, which kept the old
 * `computed`-based `rerender: true` render path. Under that path the render
 * runs without an active Vapor instance, so child components (such as
 * `PortalLayout` with `useRoute()`) lose `provide`/`inject`. Re-export the
 * single package implementation instead.
 */
export { dc, defineComponent } from "@pg/ui";
export type { DCExpose, SetupCtx } from "@pg/ui";
