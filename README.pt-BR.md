> **Idioma:** [English](README.md) | **Português (BR)**

# EcoLLM — Economizador de Tokens para Antigravity

O EcoLLM é uma CLI em Rust de alta performance e um Plugin para o Antigravity que reduz agressivamente o consumo de tokens comprimindo saídas verbosas de terminal de forma transparente, preservando erros e stacktraces, salvando logs completos em cache sob demanda e exibindo telemetria sem gastar tokens do modelo.

## Funcionalidades

- **Compressão Transparente de Terminal (`PreToolUse`)**: Intercepta chamadas `run_command` e comprime saídas de `git`, test runners (`cargo test`, `pytest`, `jest`, `vitest`, `go test`, `dotnet test`), builds/gerenciadores de pacote (`cargo`, `npm`, `pnpm`, `yarn`, `bun`, `pip`, `uv`, `tsc`, `go`, `dotnet`, `mvn`, `gradle`), CLIs DevOps (`gh`, `docker`, `kubectl`, `helm`, `terraform`), sistema de arquivos/busca (`ls`, `dir`, `Get-ChildItem`, `tree`, `rg`, `grep`, `Select-String`, `sls`, `find`) e comandos genéricos.
- **Agressivo por Padrão**: Usa o perfil `aggressive` por padrão (com `balanced` e `passthrough` disponíveis) para maximizar a economia de tokens no Antigravity, sempre preservando erros de compilação, testes falhando, diffs e stacktraces. Toda saída original fica salva no cache local (`ecollm raw <id>`).
- **Telemetria Zero-Token (`PreInvocation`)**: Exibe marcos de economia, indicador de cota e alertas de janela de contexto (`/compact`) via `metadata.user_markdown` sem consumir tokens do modelo.
- **Regras Enxutas & Skills Embutidas**: Inclui `rules/AGENTS.md` (política Always-ON), `skills/ecollm/SKILL.md` e `skills/auto-capture/SKILL.md`.
- **EcoLLM Gauge (MCP App, Chip + Popover)**: Chip compacto inline (`ecollm_gauge` / `ui://ecollm/gauge.html`) com velocímetro do Antigravity (`transcript.jsonl` vs. `daily_quota_tokens` calibrável), burn rate, sparkline, efetividade por filtro e troca de perfil.
- **Extensão Status Bar na IDE (`ide-extension/`)**: Chip nativo na barra de status do Antigravity IDE / VS Code (`AGY · +saved`), tooltip detalhado, menu rápido (QuickPick) e painel Cockpit. Empacotada em `ecollm-statusbar.vsix` e instalada automaticamente pelo `ecollm init`.
- **Autoinstalável e Portátil**: `ecollm init` embute o plugin inteiro + o VSIX da IDE, configura `config.json`, `mcp_config.json`, registra no `PATH` e executa `ecollm doctor` — zero caminhos hardcoded.

---

## Instalação Rápida (Sem Precisar de Rust)

### Windows

#### Opção A — Baixar ZIP e Dar Duplo Clique (Mais Fácil)
1. Baixe o ZIP do repositório no GitHub (**Code → Download ZIP**) e extraia a pasta.
2. Dê um **duplo clique em `install.bat`** na pasta extraída.
   - Ele usa o binário pré-compilado `dist/ecollm.exe` que já vem no repositório (sem precisar de Rust/Cargo) e contorna automaticamente o bloqueio de `ExecutionPolicy` do PowerShell.

#### Opção B — Comando Único no PowerShell (via GitHub Releases)
```powershell
irm https://raw.githubusercontent.com/lucasmrthomaz/EcoLLM/main/scripts/install.ps1 | iex
```

#### Opção C — Repositório Clonado (PowerShell)
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1
```

### Linux / macOS

#### Opção A — Comando Único (via GitHub Releases)
```bash
curl -fsSL https://raw.githubusercontent.com/lucasmrthomaz/EcoLLM/main/scripts/install.sh | bash
```

#### Opção B — Repositório Clonado
```bash
chmod +x ./scripts/install.sh
./scripts/install.sh
```

> **Como funciona o modo Smart Auto:** Por padrão, `install.ps1` e `install.sh` usam o binário local se existir (`target/release/` ou `dist/ecollm.exe` no Windows); caso contrário, baixam automaticamente o binário da última GitHub Release; e só exigem Rust (`cargo`) se você passar `-Build` / `--build` (ou como fallback local).

### Passos Pós-Instalação
1. **Abra um novo terminal** para o `PATH` entrar em vigor e verifique:
   ```bash
   ecollm doctor --e2e
   ```
2. **Recarregue o Antigravity IDE** para ativar a extensão da barra de status e o servidor MCP:
   - Pressione `Ctrl+Shift+P` (`Cmd+Shift+P` no macOS) → execute **`Developer: Reload Window`**.

---

## Uso da CLI

```bash
ecollm stats                  # Ver resumo de tokens economizados
ecollm raw <id>               # Recuperar saída bruta completa do cache
ecollm mode <aggressive|balanced|passthrough>
ecollm gauge                  # Ver snapshot de cota e economia do Antigravity
ecollm doctor                 # Verificar saúde do plugin e hooks
ecollm doctor --e2e           # Diagnóstico E2E somente leitura
ecollm init --uninstall       # Remover o plugin instalado
```

---

## Compilar a partir do Código-Fonte (Desenvolvedores)

### Pré-requisitos
- **Rust toolchain** (obrigatório): instale em [rustup.rs](https://rustup.rs).
- **Node.js 20+** (necessário apenas se você alterar `ui/` ou `ide-extension/`; `ui/dist/gauge.html` e `ide-extension/ecollm-statusbar.vsix` já vêm pré-compilados no repo).

### Ordem Completa de Build
O `cargo build` embute `ui/dist/gauge.html` e `ide-extension/ecollm-statusbar.vsix` no binário Rust. Se você alterar a UI ou a extensão, compile nesta ordem exata:

```powershell
# 1. Compilar UI do Gauge (atualiza ui/dist/gauge.html e ide-extension/src/cockpitHtml.ts)
cd ui
npm install
npm run build
cd ..

# 2. Compilar e empacotar extensão da IDE (atualiza ide-extension/ecollm-statusbar.vsix)
cd ide-extension
npm install
npm run compile
npm run build
npm run package
cd ..

# 3. Compilar binário Rust release e instalar
.\scripts\install.ps1 -Build   # Windows
# ou: ./scripts/install.sh --build  # Linux / macOS
```

### Rodar Testes
```bash
cargo test                     # Testes unitários e de integração em Rust
cd ide-extension && npm run test:dom   # Testes DOM do Webview
```

---

## Solução de Problemas (Troubleshooting)

- **Windows PowerShell: *"a execução de scripts foi desabilitada neste sistema"***
  Use o **`install.bat`** (duplo clique) ou execute:
  ```powershell
  powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1
  ```
- **Aviso do Windows SmartScreen ao abrir `install.bat` ou `dist/ecollm.exe`**
  Binários sem assinatura digital baixados da internet podem acionar o SmartScreen do Windows. Clique em **Mais informações → Executar assim mesmo**, ou compile localmente com `.\scripts\install.ps1 -Build`.
- **`ecollm` não é reconhecido após instalar**
  Feche o terminal atual e abra um **novo** terminal para atualizar o `PATH`, ou chame diretamente `%USERPROFILE%\.gemini\config\plugins\ecollm\bin\ecollm.exe` (`~/.gemini/config/plugins/ecollm/bin/ecollm` no Linux/macOS).
- **Extensão da barra de status ainda mostra versão antiga**
  Pressione `Ctrl+Shift+P` (`Cmd+Shift+P` no macOS) e execute **`Developer: Reload Window`**.
- **Desinstalar o EcoLLM**
  ```bash
  ecollm init --uninstall
  ```
