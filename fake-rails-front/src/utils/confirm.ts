import { ref } from "vue";

export interface ConfirmRequest {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: "danger" | "primary";
}

const pending = ref<ConfirmRequest | null>(null);
let resolver: ((value: boolean) => void) | null = null;

export const confirmRequest = pending;

export const askConfirm = (request: ConfirmRequest): Promise<boolean> => {
  if (resolver) {
    resolver(false);
    resolver = null;
  }
  pending.value = request;
  return new Promise<boolean>((resolve) => {
    resolver = resolve;
  });
};

export const resolveConfirm = (value: boolean): void => {
  const current = resolver;
  resolver = null;
  pending.value = null;
  current?.(value);
};
