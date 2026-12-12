import { describe, expect, it } from "vitest";
import { ref } from "vue";
import { dc } from "../src/lib/dc";
import { PgAuthorityMatrix, type PgAuthorityGroup } from "../src/inputs/PgAuthorityMatrix";
import { mount, nextFrame } from "./helpers/render";

const catalog: PgAuthorityGroup[] = [
    {
        id: "identity",
        title: "Users & Role Management",
        description: "Staff accounts and role definitions.",
        icon: "mdi-shield-account-outline",
        accentToken: "--pg-cat-identity",
        authorities: [
            {
                key: "user:read",
                title: "Read users",
                description: "View staff accounts and their access.",
                level: "READ",
            },
        ],
    },
];

const Host = dc(() => {
    const value = ref<string[]>([]);
    const denied = ref<string[]>([]);
    return () => (
        <div>
            <PgAuthorityMatrix
                catalog={catalog}
                mode="role"
                modelValue={value.value}
                onUpdate:modelValue={(next: string[]) => (value.value = next || [])}
                denied={denied.value}
                onUpdate:denied={(next: string[]) => (denied.value = next || [])}
            />
            <span class="state">{value.value.join(",")}</span>
            <span class="denied">{denied.value.join(",")}</span>
        </div>
    );
}, { inheritAttrs: false });

describe("authority matrix selection", () => {
    it("emits the selected key when an authority card is clicked", async () => {
        const { el, unmount } = mount(Host, {});
        const card = el.querySelector(".pg-auth-card") as HTMLElement;
        expect(card).toBeTruthy();
        card.click();
        await nextFrame();
        expect(el.querySelector(".state")?.textContent).toBe("user:read");
        unmount();
    });
});
