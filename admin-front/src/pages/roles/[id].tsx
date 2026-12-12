import { dc } from "@/utils/dc";
import { useRoute } from "vue-router";
import RoleWorkspace from "./components/RoleWorkspace";

const RoleDetailPage = dc(() => {
    const route = useRoute();
    return () => <RoleWorkspace roleId={String(route.params.id || "")} />;
});

export default RoleDetailPage;
