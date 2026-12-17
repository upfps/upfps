import { useEffect, useRef } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { GITHUB_URL, SHARE_URL, TG_GIFT_USER, USDT_TRC20 } from "../config";
import { locale } from "../i18n";
import { mountSocial, localPage } from "../upfps-challenge/social.mjs";

export const destinations = { GITHUB_URL, SHARE_URL, TG_GIFT_USER, USDT_TRC20 };
export async function openSocial(url: string) {
  const valid = [GITHUB_URL, "https://t.me/" + TG_GIFT_USER];
  for (const lang of ["ru","en","es"]) valid.push(localPage(lang),localPage(lang,"results/"));
  if (!valid.includes(url)) throw Error("Unexpected destination");
  await openUrl(url);
}
export function UpFPSLinks() {
  const ref = useRef<HTMLDivElement>(null);
  const lang = locale();
  useEffect(() => {
    if (ref.current) return mountSocial(ref.current,{ mode:"links",lang,author:destinations,open:openSocial });
  },[lang]);
  return <div ref={ref} style={{flexShrink:0,minWidth:0}} />;
}
