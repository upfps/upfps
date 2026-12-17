import { FpsCard } from "../components/FpsCard";
import type { PageId } from "../components/Sidebar";
import { useGameMode } from "../hooks/useGameMode";
import { useFps } from "../hooks/useLive";
import { t } from "../i18n";

/** «Замер FPS» — отдельным разделом: в «Мониторинге» дети его не находили. */
export function Benchmark({ onNavigate }: { onNavigate: (id: PageId) => void }) {
  const fps = useFps();
  const gm = useGameMode();
  return (
    <main className="page">
      <div className="page-head">
        <div>
          <h1 className="h1">{t("Замер FPS")}</h1>
          <p className="sub">{t("Сколько кадров даёт игра до и после настройки — в цифрах, а не на глаз.")}</p>
        </div>
      </div>
      <FpsCard fps={fps} gm={gm.status} runGameMode={gm.run} onNavigate={onNavigate} />
      {gm.error && <span className="small warn">{gm.error}</span>}
    </main>
  );
}
