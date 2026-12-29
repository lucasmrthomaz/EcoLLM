# EcoLLM v0.2.0-alpha.1 — Benchmark de Eficiência (Aggressive vs. Sem EcoLLM)

- **Data:** 2026-12-28
- **Perfil:** `aggressive` (padrão da v0.2.0-alpha.1)
- **Binário:** `ecollm 0.2.0-alpha.1` (`target/release/ecollm.exe`)

## 1. Benchmark Controlado (6 Comandos Reais no Repositório)

Comparação direta executando os comandos reais no workspace e medindo a saída bruta (**Sem EcoLLM / Desligado**) contra a saída comprimida via `ecollm compress` (**Com EcoLLM Aggressive**). *(Nota: no hook `ecollm exec`, quando a saída comprimida não é menor que a bruta, o conteúdo original é preservado sem acréscimo.)*

| Comando | Linhas (Sem → Com) | Tokens Sem EcoLLM | Tokens Com EcoLLM (`aggressive`) | Tokens Economizados | Redução |
|---|---:|---:|---:|---:|---:|
| `cargo test` | 52 → 15 | 829 | 174 | **655** | **79.0%** |
| `cargo clippy --all-targets` | 26 → 8 | 296 | 74 | **222** | **75.0%** |
| `git log -n 40` | 246 → 18 | 2,275 | 475 | **1,800** | **79.1%** |
| `Select-String -Path src\*.rs -Pattern "pub fn "` | 76 → 53 | 1,873 | 621 | **1,252** | **66.8%** |
| `git diff main --stat` | 49 → 49 | 778 | 778 | 0 | 0.0% |
| `Get-ChildItem -Recurse -File src,plugin,ui\src,ide-extension\src` | 37 → 37 | 365 | 365 | 0 | 0.0% |
| **Total (6 comandos)** | **486 → 180** | **6,416** | **2,487** | **3,929** | **61.2%** |
| **Total (4 comandos verbosos comprimidos)** | **400 → 94** | **5,273** | **1,344** | **3,929** | **74.5%** |

## 2. E se o EcoLLM não estivesse ligado? (Impacto Real Registrado)

### Histórico real de comandos de terminal (`ecollm stats --json`)

Considerando exclusivamente os **149 comandos de terminal** registrados em `metrics.jsonl` (`test`, `git`, `fs`, `build`, `devops`, `generic`):

| Categoria | Comandos | Sem EcoLLM (Raw) | Com EcoLLM | Economizado | Redução |
|---|---:|---:|---:|---:|---:|
| `fs` | 60 | 252,792 | 44,280 | 208,515 | 82.5% |
| `test` | 5 | 4,617 | 728 | 3,889 | 84.2% |
| `git` | 46 | 53,327 | 16,023 | 37,304 | 70.0% |
| `generic` | 26 | 46,465 | 23,783 | 22,687 | 48.8% |
| `devops` | 2 | 301 | 291 | 10 | 3.3% |
| `build` | 10 | 1,254 | 1,223 | 32 | 2.6% |
| **Total Terminal** | **149** | **358,756** | **86,320** | **272,436** | **75.9%** |

- **Sem EcoLLM:** esses 149 comandos teriam injetado **358,756 tokens** diretamente na janela de contexto do Antigravity (~**2.8x** a janela de 128k).
- **Com EcoLLM:** apenas **86,320 tokens** entraram no contexto (**4.16x** mais comandos cabem no mesmo orçamento de contexto), preservando erros, diagnósticos e logs completos sob demanda via `ecollm raw <id>`.

### Sessão/Janela atual do Antigravity (`ecollm gauge --json`)

- **Janela 5h calibrada:** `4,330,780` / `9,568,745` tokens (`45.3%` usados, `54.7%` restantes)
- **Sem EcoLLM hoje (comandos interceptados após ativação):** `4,331,402` tokens (`622` tokens economizados nos primeiros 4 comandos desta sessão, incluindo `88.6%` em `cargo test`).

## 3. Verificação Ground-Truth (Prova End-to-End e Auditoria em Disco)

### A. Execução real pelo caminho do hook (`ecollm exec --shell pwsh --b64 ...`, `ECOLLM_DATA_DIR` isolado)

| Teste Real (`ecollm exec`) | Exit Code (Esperado → Real) | Sinal Preservado | Raw Cache em Disco (`cache/<id>.txt`) | Bytes Logged vs. Disco | Tokens (Raw → Comprimido) | Redução |
|---|---:|---:|---:|---:|---:|---:|
| `cargo test` | `0 → 0` | `38 passed` (`true`) | `8c72edaa` | `2,926 B == 2,926 B` | `683 → 80` (`-603`) | **88.3%** |
| `git log -n 40` | `0 → 0` | commits compactados | `a815959d` | `8,855 B == 8,855 B` | `2,090 → 471` (`-1,619`) | **77.5%** |
| Comando com erro (`exit 1`) | `1 → 1` | `error[E0425]` (`true`) | `4311985c` | `316 B == 316 B` | `75 → 73` (`-2`) | **2.7%** |

- `ecollm raw <id>` retornou o conteúdo bruto integral de todos os 3 IDs.

### B. Reconciliação independente do `metrics.jsonl` real vs. `ecollm stats --json`

Auditoria independente lendo `$env:USERPROFILE\.gemini\antigravity\plugin_data\ecollm\metrics.jsonl` diretamente via PowerShell e comparando com `ecollm stats --json`:

- **Total de entradas:** `212 == 212`
- **Raw tokens totais:** `4,497,116 == 4,497,116`
- **Compressed tokens totais:** `120,084 == 120,084`
- **Saved tokens totais:** `4,377,041 == 4,377,041`
- **Apenas terminal (149 comandos):** `358,756` raw → `86,328` comprimidos = **272,437 tokens economizados (`75.94%`)**
- **Spot-check em disco (`cache/*.txt`, 8 arquivos recentes):** **8/8** com correspondência exata de byte (`raw_bytes == DiskBytes`: `10,861`, `21,862`, `10,837`, `53,041`, `16,208`, `127`, `397`, `2,982` bytes).
