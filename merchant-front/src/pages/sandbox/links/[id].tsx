import { dc } from "@/utils/dc";
import { PaymentLinkDetailView } from "@/features/links/PaymentLinkDetailView";

const SandboxLinkDetailPage = dc(() => {
    return () => <PaymentLinkDetailView sandbox={true} />;
});

export default SandboxLinkDetailPage;
