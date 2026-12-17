import { createSlot } from "vue";
import { dc } from "@/utils/dc";
import { PgCard, PgThemeLanguageControls } from "@pg/ui";

export const HostedLayout = dc(
  (props: { title?: string; subtitle?: string }, _expose, { slots }) => {
    return () => (
      <div class="pg-hosted">
        <div class="pg-hosted__card">
          <div class="fr-hosted-toolbar">
            <PgThemeLanguageControls compact />
          </div>
          <PgCard title={props.title ?? ""} subtitle={props.subtitle ?? ""}>{createSlot("default")}</PgCard>
        </div>
      </div>
    );
  },
  { slots: ["default"], props: ["title", "subtitle"] },
);

export default HostedLayout;
