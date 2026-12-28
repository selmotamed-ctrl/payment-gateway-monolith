import { dc } from "@/utils/dc";
import { PaymentLinkDetailView } from "@/features/links/PaymentLinkDetailView";

const LinkDetailPage = dc(() => {
    return () => <PaymentLinkDetailView sandbox={false} />;
});

export default LinkDetailPage;
