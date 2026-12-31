# Glint

Um indicador de volume leve e minimalista para Windows, escrito em Rust. Ele substitui o indicador padrão do sistema, mostra o brilho da tela em notebooks e a mídia que está tocando, com botões de controle, e também avisa quando Caps Lock, Num Lock, Scroll Lock e Fn Lock são ativados ou desativados.

![Painel de configurações do Glint](docs/painel.png)

## Recursos

- **Seis layouts de volume:** Traços, Linha, Blocos, Anel, Número e Vertical.
- **Seis layouts de brilho para notebooks:** Raios, Linha, Blocos, Cápsula, Sol e Vertical.
- **Seis layouts de multimídia:** Compacto, Cartão, Capa, Vertical, Cápsula e Faixa. Mostram a capa, o título e o artista, com botões de anterior, pausar e próximo.
- **Nove posições na tela** para o volume, o brilho, a multimídia e o microfone, cada um com a sua.
- **Microfone:** mostra quando ele fica mudo ou volta, com um atalho para silenciar e ativar. O aviso de mudo pode ficar fixo na tela.
- **Modo Jogo:** não mostra nada enquanto um jogo estiver em primeiro plano.
- **Cores e fonte personalizáveis**, com cores próprias para o volume, o brilho, a multimídia, o microfone e cada tecla, e com a opção de seguir a cor de destaque do Windows.
- **Indicadores de teclas:** cada tecla pode ser ligada ou desligada e tem seu próprio estilo e suas próprias cores. Também dá para usar as mesmas cores em tudo.
- **Seis efeitos nas teclas:** Líquido, Onda, Giro, Pixels, Salto e Faíscas. Cada tecla pode ter o seu, ou todas usam o mesmo.
- **Tempos ajustáveis em milissegundos:** quanto o indicador fica na tela, quanto dura o efeito das teclas e quanto a multimídia fica na tela. Cada um tem um botão para voltar ao padrão.
- **Volume do Windows, se preferir:** você pode manter o indicador original e usar só os das teclas.
- **Atualizações pelo próprio painel:** o Glint avisa quando há uma versão nova.
- **Início automático com o Windows.**

![Caps Lock sendo desativado, com o líquido descendo](docs/liquido.png)

## Instalação

Requer Windows 10 ou 11 de 64 bits.

Execute o instalador `Glint-Setup-<versão>.exe`. Ele instala apenas para o seu usuário e não pede permissão de administrador. Se ainda não houver um instalador publicado, veja [como compilar](#compilar).

**Para atualizar**, clique em **Instalar** no rodapé do painel quando houver uma versão nova, ou em **Verificar atualizações**, no menu ☰ do painel. O Glint baixa o instalador daqui do GitHub, atualiza e abre o painel de novo, mantendo suas configurações. Na versão 0.5.0, que ainda não tem esse botão, baixe o instalador novo e execute por cima, sem desinstalar.

Para saber se há uma versão nova, o Glint consulta a página de releases no GitHub uma vez por dia, ao abrir o painel e quando você pede. Nenhum dado seu é enviado.

## Como usar

O programa fica na bandeja do sistema, perto do relógio:

- **Clique esquerdo:** abre as configurações.
- **Clique direito:** mostra o menu com **Configurações** e **Sair**.

As mudanças são salvas na hora, e o indicador aparece na tela para você ver o resultado. Nos seletores de cor e de fonte, confirme em **Aplicar**.

### Sobre a multimídia

O cartão funciona com programas que informam ao Windows o que estão tocando, como o Spotify, players de música e o YouTube no navegador. Ele aparece quando a mídia começa, pausa ou muda, e sempre que você mexe no volume, mesmo com a mídia pausada. Fica na tela pelo tempo escolhido em **Tempo** (4 segundos, no padrão) e enquanto o mouse estiver sobre ele.

Os botões de anterior e próximo ficam apagados quando o programa não os oferece, como em um vídeo do YouTube fora de uma playlist. Para que o cartão apareça só quando você mexe no volume, desative **Mostrar ao tocar, pausar ou trocar de mídia** em **Multimídia**. Para nunca mostrá-lo, desative **Mostrar a multimídia**.

### Sobre o microfone

O atalho padrão é **Ctrl + Alt + M** e funciona em qualquer programa. Para trocar, clique nele em **Microfone** e pressione as teclas novas. Com **Manter na tela enquanto estiver mudo**, o aviso só some quando o microfone volta.

O Glint acompanha o mudo do Windows. O botão de mudo de alguns programas, como o Discord, só vale dentro deles e não aparece no Glint.

### Sobre o Modo Jogo

O Glint reconhece os jogos que o Windows identifica, os que estão nas pastas mais comuns, como as da Steam, e os que usam tela cheia exclusiva. Um jogo em janela, fora dessas pastas, pode não ser reconhecido. As teclas de volume e o atalho do microfone continuam funcionando durante o jogo.

### Sobre o brilho

Quando o brilho da tela do notebook muda, o Glint usa o layout escolhido em **Brilho**. No Windows 11, ele oculta o indicador do sistema quando reconhece a janela de brilho. Para manter apenas o indicador do Windows, desative **Mostrar o brilho** no painel. O Glint não mostra o brilho de monitores externos.

### Sobre o Fn Lock

O Windows não informa o estado do Fn Lock. Alguns teclados enviam um sinal que o programa consegue reconhecer: em **Fn Lock**, no menu ☰ do painel, clique em **Detectar** e pressione a tecla. Se nada acontecer, o seu teclado trata a tecla internamente e não há como exibi-la.

## Compilar

Não é preciso ter o Visual Studio. Instale o Rust pelo [rustup](https://rustup.rs) e prepare as ferramentas:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
rustup target add x86_64-pc-windows-gnullvm
```

Depois, na pasta do projeto:

```powershell
cargo build --release
```

O programa fica em `target\x86_64-pc-windows-gnullvm\release\glint.exe`. Para rodar os testes, use `cargo test`.

### Gerar o instalador

Com o [Inno Setup 6](https://jrsoftware.org/isinfo.php) instalado, execute os dois comandos. O primeiro compila sem gravar no programa o caminho da sua pasta de usuário:

```powershell
cargo build --release --config "target.x86_64-pc-windows-gnullvm.rustflags=['--remap-path-prefix=$env:USERPROFILE=~']"
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" installer\setup.iss
```

Se o Inno Setup estiver em outra pasta, ajuste o caminho. O instalador é criado em `dist\`.

## Tecnologias

- [Rust](https://www.rust-lang.org) com o crate [`windows`](https://crates.io/crates/windows), direto sobre a API do Windows
- Direct2D e DirectWrite para o desenho
- Core Audio para o volume
