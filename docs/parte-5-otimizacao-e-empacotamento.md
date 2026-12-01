# Parte 5 — Otimização, Verificação e Empacotamento (Windows + Linux)

## Objetivo
Validar o comportamento ponta a ponta, otimizar o binário `release` e verificar o consumo de memória e ausência de regressões nas regras multiplataforma.

## Arquivos Envolvidos
- `Cargo.toml` (perfil `[profile.release]`)
- Checklist de verificação manual e automatizada

## Especificação Detalhada

### 1. Otimização de Build (`Cargo.toml`)
Adicionar perfil `release` enxuto:
```toml
[profile.release]
opt-level = "s"
lto = "thin"
codegen-units = 1
strip = true
```
- Verificar que `eframe` continua com `default-features = false` e apenas `glow`, `default_fonts`, `wayland`, `x11` (sem `wgpu`).
- Verificar que `tokio` possui apenas as features utilizadas.

### 2. Auditoria das Invariantes (`AGENTS.md`)
- [ ] `#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]` presente em `src/main.rs`.
- [ ] Todas as chamadas a `Command` (`mpv` e `yt-dlp`) aplicam `.creation_flags(0x08000000)` sob `#[cfg(windows)]`.
- [ ] Nenhum `unwrap()` ou `panic!()` em caminhos de I/O, rede ou parse.
- [ ] `Drop` encerra o `mpv` corretamente tanto pelo botão fechar da janela quanto por encerramento inesperado.

### 3. Checklist de Testes Ponta a Ponta
1. **Binários ausentes:** Renomear temporariamente `mpv`/`yt-dlp` e confirmar que a UI abre normalmente exibindo erro claro na barra de status.
2. **Cookies e Biblioteca:** Configurar `cookies.txt` (e `browser:firefox` no Linux), sincronizar biblioteca e abrir uma playlist privada.
3. **Cache:** Fechar e reabrir o app; confirmar abertura instantânea com as playlists em cache.
4. **Pesquisa:** Testar filtro local na playlist e busca remota (`Enter`) no YouTube Music.
5. **Reprodução contínua:** Testar Play/Pause, Seek, Volume, Shuffle, Repeat (`Off`/`All`/`One`) e transição automática ao fim da faixa (`end-file`).
6. **Consumo de RAM:** Medir em build `--release` (processo `ytm-lite` + `mpv` em reprodução contínua), garantindo que permaneça enxuto e próximo da meta de ~45 MB.
7. **Processos órfãos:** Fechar o app durante a reprodução e confirmar no Gerenciador de Tarefas (Windows) ou `ps aux | grep mpv` (Linux) que não restou nenhum processo `mpv`.
