// Gateway code → payer rail. The tester manual prints rail / gateway in this order.
export const EMULATED_PROVIDERS = {
  cbl_lypay: "ly_pay", dpay: "dpay", edfali: "edfali", evo_pay: "evopay",
  gpay_libya: "gpay_libya", hawelli: "hawelli", libyana: "libyana", masrefy: "masrefy_pay",
  moamalat: "moamalat", mobicash: "mobicash", mpgs: "mpgs", mypay: "mypay",
  neompay: "neompay", numo_pay: "numo_pay", onepay: "onepay", plutu: "plutu",
  sadad: "sadad", sahara: "sahara_pay", tlync: "tlync", yussor: "yussor_pay",
} as const;

// Admin rail identifiers describe checkout choices. Some differ from simulator rail aliases.
export const SANDBOX_RAILS = {
  ...EMULATED_PROVIDERS,
  cbl_lypay: "lypay",
  evo_pay: "evo_pay",
  moamalat: "moamalat_card",
  neompay: "neompay_wallet",
  sahara: "sahara",
  yussor: "yussor",
} as const;
