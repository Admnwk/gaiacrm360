# Instalação no Android

O aplicativo do gaiacrm360 para celular é o mesmo programa da tela do computador, ligado ao servidor da loja pela rede
(Wi-Fi ou cabo). Ele não guarda os dados no celular: quem guarda é o computador onde o `gaiacrm360.exe` roda. Precisa
de Android 8 ou mais novo, num celular de 64 bits (arm64, que é quase todo celular de 2017 em diante).

## 1. Preparar o computador da loja

No computador do gaiacrm360, em **Configurações > Uso pela rede**, ligue o uso pela rede (veja a seção 7 da
[instalação no Windows](INSTALACAO_WINDOWS.md)). O quadro **Aplicativo do celular** mostra os endereços, o código de
16 caracteres e um QR para cada endereço.

## 2. Baixar e conferir

1. No celular, baixe o `gaiacrm360-vX.Y.Z-android-arm64.apk` na página de versões do repositório
   (<https://github.com/Admnwk/gaiacrm360/releases>).
2. Se quiser conferir o arquivo: o SHA-256 dele está publicado na página da versão. Num computador, com o arquivo
   baixado, `Get-FileHash .\gaiacrm360-vX.Y.Z-android-arm64.apk -Algorithm SHA256` (PowerShell) ou
   `sha256sum gaiacrm360-vX.Y.Z-android-arm64.apk` (Linux) tem de dar o mesmo número.

## 3. Instalar

Abra o arquivo baixado. Na primeira vez o Android pede para permitir a instalação vinda daquele aplicativo (o
navegador ou o gerenciador de arquivos): **Configurações > Permitir desta fonte**, volte e toque em **Instalar**. O
aplicativo não vem da loja do Google, por isso o aviso.

O Play Protect pode avisar que o aplicativo não é conhecido: **Mais detalhes > Instalar assim mesmo**.

## 4. Ligar ao servidor da loja

Na primeira abertura o aplicativo pede o servidor:

* toque em **Ler o QR do computador** e aponte a câmera para um dos QR do quadro **Aplicativo do celular**; ou
* digite um dos endereços e o código de 16 caracteres (com ou sem espaço).

O código garante que o aplicativo fala com o servidor da loja e não com outro: no celular não é preciso instalar
certificado nenhum. Depois entre com o seu usuário e a sua senha, como no computador.

## 5. Atualizar

Baixe o APK da versão nova e instale por cima: os dados continuam no servidor e a ligação com ele fica. Todas as
versões saem assinadas com a mesma chave do projeto; o Android recusa instalar por cima um arquivo assinado por outra
chave (aviso "conflito com um pacote existente"). Se aparecer esse aviso, o arquivo não é desta página: não instale.

## 6. Tema

O aplicativo segue o claro ou escuro do celular até você escolher um no menu do usuário; a escolha fica lembrada.

## 7. Arquivos e troca de aparelho

Anexo, lista exportada, cópia do titular e certificado baixados no aplicativo vão para a pasta **Downloads** do celular. Precisa do
Android 10 ou mais novo; nos anteriores o aplicativo avisa, e o arquivo se baixa pelo computador.

O Android não copia a sessão nem o servidor ligado para a conta Google ou para um celular novo: no aparelho novo, instale, ligue ao
servidor (passo 4) e entre de novo.
