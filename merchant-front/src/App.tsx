import {PgApp, PgProvider} from "@pg/ui";
import { useRouter } from "vue-router";
import { RouterView } from "vue-router/experimental/vapor";
import { dc } from "@/utils/dc";
import { createUiConfig } from "./uiConfig";
import "./styles/globals/app.scss";

const App = dc(() => {
    const router = useRouter();
    const config = createUiConfig(router);
    return () => (
        <PgProvider config={config}>
            <PgApp style={{ width: "100%" }}>
                <RouterView />
            </PgApp>
        </PgProvider>
    );
});

export default App;
