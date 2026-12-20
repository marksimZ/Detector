import React, { useEffect, useState } from "react";
import { CheckCircle2, FolderSearch, Plus, Save, Trash2, XCircle } from "lucide-react";
import { api } from "../../lib/tauri";
import { fmtTokens, harnessMeta } from "../../lib/format";
import type { AppSettings, ModelCatalogEntry, WatchPathHealth } from "../../types/telemetry";

interface ModelCatalogViewProps {
  settings: AppSettings;
  onSettingsUpdated: (s: AppSettings) => void;
  watchHealth: WatchPathHealth[];
}

export const ModelCatalogView: React.FC<ModelCatalogViewProps> = ({
  settings,
  onSettingsUpdated,
  watchHealth,
}) => {
  const [catalog, setCatalog] = useState<ModelCatalogEntry[]>([]);
  const [localSettings, setLocalSettings] = useState<AppSettings>(settings);
  const [savedFlag, setSavedFlag] = useState(false);

  const [newEntry, setNewEntry] = useState<ModelCatalogEntry>({
    model_pattern: "",
    display_name: "",
    provider: "custom",
    context_window: 272000,
    input_price_per_m: 1.5,
    cache_read_price_per_m: 0.15,
    cache_write_price_per_m: 1.5,
    output_price_per_m: 8.0,
    updated_at: 0,
  });

  useEffect(() => {
    api.getModelCatalog().then(setCatalog);
  }, []);

  useEffect(() => {
    setLocalSettings(settings);
  }, [settings]);

  const handleSaveSettings = async () => {
    const res = await api.updateAppSettings(localSettings);
    onSettingsUpdated(res);
    setSavedFlag(true);
    setTimeout(() => setSavedFlag(false), 1800);
  };

  const handleToggleAutostart = async (next: boolean) => {
    const applied = await api.setAutostart(next);
    const updated = { ...localSettings, autostart_enabled: applied };
    setLocalSettings(updated);
    onSettingsUpdated(updated);
  };

  const handleToggleGhost = async (next: boolean) => {
    const applied = await api.setHudClickThrough(next);
    const updated = { ...localSettings, hud_click_through: applied };
    setLocalSettings(updated);
    onSettingsUpdated(updated);
  };

  const handleAddOrUpdate = async (entry: ModelCatalogEntry) => {
    if (!entry.model_pattern.trim()) return;
    const updated = await api.upsertModelCatalogEntry({
      ...entry,
      display_name: entry.display_name || entry.model_pattern,
    });
    setCatalog(updated);
    if (entry === newEntry) {
      setNewEntry({
        ...newEntry,
        model_pattern: "",
        display_name: "",
      });
    }
  };

  const handleDelete = async (pattern: string) => {
    const updated = await api.deleteModelCatalogEntry(pattern);
    setCatalog(updated);
  };

  return (
    <div className="h-full overflow-y-auto p-6 space-y-6">
      {/* Alert Thresholds, Desktop Behavior & Watch Paths */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-4">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-semibold text-zinc-100">基础配置</h2>
            <button
              onClick={handleSaveSettings}
              className="flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-400"
            >
              <Save className="h-3.5 w-3.5" />
              {savedFlag ? "已保存" : "保存"}
            </button>
          </div>

          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="block text-[11px] text-zinc-400 mb-1">预警 %</label>
              <input
                type="number"
                value={localSettings.warn_threshold_pct}
                onChange={(e) =>
                  setLocalSettings({
                    ...localSettings,
                    warn_threshold_pct: Number(e.target.value),
                  })
                }
                className="w-full rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-xs text-zinc-200"
              />
            </div>
            <div>
              <label className="block text-[11px] text-zinc-400 mb-1">爆窗 %</label>
              <input
                type="number"
                value={localSettings.critical_threshold_pct}
                onChange={(e) =>
                  setLocalSettings({
                    ...localSettings,
                    critical_threshold_pct: Number(e.target.value),
                  })
                }
                className="w-full rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-xs text-zinc-200"
              />
            </div>
            <div>
              <label className="block text-[11px] text-zinc-400 mb-1">日预算 $</label>
              <input
                type="number"
                step="0.5"
                value={localSettings.daily_budget_usd}
                onChange={(e) =>
                  setLocalSettings({
                    ...localSettings,
                    daily_budget_usd: Number(e.target.value),
                  })
                }
                className="w-full rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-xs text-zinc-200"
              />
            </div>
          </div>

          {/* Desktop Toggles */}
          <div className="grid grid-cols-2 gap-3 pt-1">
            <label
              title="登录 Windows 时静默驻留托盘"
              className="flex items-center justify-between rounded-lg border border-white/[0.07] bg-[#0B0C12] px-3 py-2 text-xs cursor-pointer"
            >
              <span className="text-zinc-300">开机自启</span>
              <input
                type="checkbox"
                checked={localSettings.autostart_enabled}
                onChange={(e) => handleToggleAutostart(e.target.checked)}
                className="accent-indigo-500 h-4 w-4"
              />
            </label>
            <label className="flex items-center justify-between rounded-lg border border-white/[0.07] bg-[#0B0C12] px-3 py-2 text-xs cursor-pointer">
              <span className="text-zinc-300">HUD 鼠标穿透</span>
              <input
                type="checkbox"
                checked={localSettings.hud_click_through}
                onChange={(e) => handleToggleGhost(e.target.checked)}
                className="accent-indigo-500 h-4 w-4"
              />
            </label>
          </div>

          <div className="space-y-2">
            <div>
              <label className="block text-[11px] text-zinc-400 mb-1">Antigravity</label>
              <input
                value={localSettings.agy_root}
                onChange={(e) =>
                  setLocalSettings({ ...localSettings, agy_root: e.target.value })
                }
                className="w-full rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-[11px] text-zinc-300"
              />
            </div>
            <div>
              <label className="block text-[11px] text-zinc-400 mb-1">Codex</label>
              <input
                value={localSettings.codex_root}
                onChange={(e) =>
                  setLocalSettings({ ...localSettings, codex_root: e.target.value })
                }
                className="w-full rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-[11px] text-zinc-300"
              />
            </div>
            <div>
              <label className="block text-[11px] text-zinc-400 mb-1">DSH</label>
              <input
                value={localSettings.dsh_root}
                onChange={(e) =>
                  setLocalSettings({ ...localSettings, dsh_root: e.target.value })
                }
                className="w-full rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-[11px] text-zinc-300"
              />
            </div>
            <div className="grid grid-cols-2 gap-2">
              <div>
                <label className="block text-[11px] text-zinc-400 mb-1">Claude Code</label>
                <input
                  value={localSettings.claude_root}
                  onChange={(e) =>
                    setLocalSettings({ ...localSettings, claude_root: e.target.value })
                  }
                  className="w-full rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-[11px] text-zinc-300"
                />
              </div>
              <div>
                <label className="block text-[11px] text-zinc-400 mb-1">Gemini CLI</label>
                <input
                  value={localSettings.gemini_root}
                  onChange={(e) =>
                    setLocalSettings({ ...localSettings, gemini_root: e.target.value })
                  }
                  className="w-full rounded-lg border border-white/10 bg-[#0B0C12] px-3 py-1.5 font-mono text-[11px] text-zinc-300"
                />
              </div>
            </div>
          </div>
        </div>

        {/* Discovery Health Card */}
        <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-3">
          <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <FolderSearch className="h-4 w-4 text-emerald-400" />
            数据源探测
          </h2>
          <div className="space-y-2">
            {watchHealth.map((w) => {
              const hm = harnessMeta(w.harness);
              return (
                <div
                  key={w.harness}
                  className="rounded-lg border border-white/[0.06] bg-[#0B0C12] p-2.5"
                >
                  <div className="flex items-center justify-between">
                    <div className="flex items-center gap-2">
                      <span
                        className={`rounded px-2 py-0.5 text-[10.5px] font-semibold ${hm.badgeClass}`}
                      >
                        {hm.label}
                      </span>
                      {w.exists ? (
                        <span className="flex items-center gap-1 text-xs text-emerald-400">
                          <CheckCircle2 className="h-3.5 w-3.5" /> 已连接
                        </span>
                      ) : (
                        <span className="flex items-center gap-1 text-xs text-zinc-500">
                          <XCircle className="h-3.5 w-3.5" /> 未发现
                        </span>
                      )}
                    </div>
                    <span className="rounded bg-white/[0.05] px-2 py-0.5 font-mono text-[11px] tabular-nums text-zinc-300">
                      {w.discovered_files}
                    </span>
                  </div>
                  <div className="mt-1 truncate font-mono text-[10.5px] text-zinc-500">
                    {w.path}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </div>

      {/* Model Pricing & Context Window Table */}
      <div className="rounded-xl border border-white/[0.07] bg-[#11131C] p-4 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-zinc-100">模型单价表</h2>
          <span className="rounded bg-white/[0.05] px-2 py-0.5 font-mono text-[10.5px] text-zinc-400">
            USD / 1M · 支持 *
          </span>
        </div>

        {/* Add new rule row */}
        <div className="grid grid-cols-2 sm:grid-cols-7 gap-2 rounded-lg border border-indigo-500/20 bg-indigo-500/[0.04] p-3">
          <input
            placeholder="模型Pattern (如 gpt-6-*)"
            value={newEntry.model_pattern}
            onChange={(e) =>
              setNewEntry({ ...newEntry, model_pattern: e.target.value })
            }
            className="sm:col-span-2 rounded border border-white/10 bg-[#0B0C12] px-2.5 py-1.5 font-mono text-xs text-zinc-200"
          />
          <input
            type="number"
            placeholder="Context"
            value={newEntry.context_window}
            onChange={(e) =>
              setNewEntry({ ...newEntry, context_window: Number(e.target.value) })
            }
            className="rounded border border-white/10 bg-[#0B0C12] px-2.5 py-1.5 font-mono text-xs text-zinc-200"
          />
          <input
            type="number"
            step="0.01"
            placeholder="In $/1M"
            value={newEntry.input_price_per_m}
            onChange={(e) =>
              setNewEntry({
                ...newEntry,
                input_price_per_m: Number(e.target.value),
              })
            }
            className="rounded border border-white/10 bg-[#0B0C12] px-2.5 py-1.5 font-mono text-xs text-zinc-200"
          />
          <input
            type="number"
            step="0.01"
            placeholder="Cache $/1M"
            value={newEntry.cache_read_price_per_m}
            onChange={(e) =>
              setNewEntry({
                ...newEntry,
                cache_read_price_per_m: Number(e.target.value),
              })
            }
            className="rounded border border-white/10 bg-[#0B0C12] px-2.5 py-1.5 font-mono text-xs text-zinc-200"
          />
          <input
            type="number"
            step="0.01"
            placeholder="Out $/1M"
            value={newEntry.output_price_per_m}
            onChange={(e) =>
              setNewEntry({
                ...newEntry,
                output_price_per_m: Number(e.target.value),
              })
            }
            className="rounded border border-white/10 bg-[#0B0C12] px-2.5 py-1.5 font-mono text-xs text-zinc-200"
          />
          <button
            onClick={() => handleAddOrUpdate(newEntry)}
            className="flex items-center justify-center gap-1 rounded bg-indigo-500 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-400"
          >
            <Plus className="h-3.5 w-3.5" /> 添加/更新
          </button>
        </div>

        <div className="overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead className="border-b border-white/[0.07] text-[11px] text-zinc-400">
              <tr>
                <th className="py-2 px-3">模型匹配规则</th>
                <th className="py-2 px-3">Provider</th>
                <th className="py-2 px-3 text-right">上下文上限</th>
                <th className="py-2 px-3 text-right">Input $/1M</th>
                <th className="py-2 px-3 text-right">Cache Hit $/1M</th>
                <th className="py-2 px-3 text-right">Output $/1M</th>
                <th className="py-2 px-3 text-right">操作</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-white/[0.05]">
              {catalog.map((c) => (
                <tr key={c.model_pattern} className="hover:bg-white/[0.02]">
                  <td className="py-2 px-3 font-mono text-indigo-300">
                    {c.model_pattern}
                  </td>
                  <td className="py-2 px-3 text-zinc-400">{c.provider}</td>
                  <td className="py-2 px-3 text-right font-mono tabular-nums text-zinc-200">
                    {fmtTokens(c.context_window)}
                  </td>
                  <td className="py-2 px-3 text-right font-mono tabular-nums text-zinc-300">
                    ${c.input_price_per_m.toFixed(3)}
                  </td>
                  <td className="py-2 px-3 text-right font-mono tabular-nums text-emerald-400">
                    ${c.cache_read_price_per_m.toFixed(3)}
                  </td>
                  <td className="py-2 px-3 text-right font-mono tabular-nums text-sky-300">
                    ${c.output_price_per_m.toFixed(3)}
                  </td>
                  <td className="py-2 px-3 text-right">
                    <button
                      onClick={() => handleDelete(c.model_pattern)}
                      className="rounded p-1 text-zinc-500 hover:bg-red-500/15 hover:text-red-400"
                      title="删除规则"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};
