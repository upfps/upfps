import { t } from "../i18n";

type Props = { title: string; text: string };

/** Раздел, модуль которого ещё не перенесён в Rust. */
export function Placeholder({ title, text }: Props) {
  return (
    <main className="page">
      <div className="page-head">
        <h1 className="h1">{title}</h1>
      </div>
      <div className="placeholder">
        <span style={{ fontWeight: 600, color: "var(--text)" }}>{t("Раздел в работе")}</span>
        <span style={{ maxWidth: 460, lineHeight: 1.5 }}>{text}</span>
      </div>
    </main>
  );
}
