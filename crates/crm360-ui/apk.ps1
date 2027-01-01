# Gera o aplicativo Android (arm64-v8a). Com -Release sai assinado com a chave do projeto, que vem do ambiente e
# nunca entra no repositorio:
#   CRM360_ANDROID_KEYSTORE        caminho do .jks (PKCS12, alias gaiacrm360)
#   CRM360_ANDROID_KEYSTORE_SENHA  a senha (a mesma da loja e da chave)
# O `dx` so' assina com os quatro campos de `[bundle.android]` escritos no Dioxus.toml: eles entram numa copia
# temporaria do arquivo, que volta ao original no fim, e o .jks fica so' durante a compilacao. O `versionCode` do
# Android (o `dx` grava sempre 1) passa a ser o numero da versao: 0.6.0 -> 600, 1.2.3 -> 10203; a atualizacao do app
# instalado so' entra com um numero maior.
# Uso (de qualquer pasta): pwsh crates/crm360-ui/apk.ps1 [-Release]
param([switch]$Release)
$ErrorActionPreference = 'Stop'
$ui = $PSScriptRoot
$raiz = (Resolve-Path (Join-Path $ui '../..')).Path
$toml = Join-Path $ui 'Dioxus.toml'
$original = [IO.File]::ReadAllBytes($toml)
# o `dx` resolve o .jks a partir da raiz do repositorio
$jksNome = 'target/assinatura-android.jks'
$jks = Join-Path $raiz $jksNome

$versao = (Select-String -Path (Join-Path $raiz 'Cargo.toml') -Pattern '^version = "(\d+)\.(\d+)\.(\d+)"' |
    Select-Object -First 1).Matches[0].Groups
$codigo = [int]$versao[1].Value * 10000 + [int]$versao[2].Value * 100 + [int]$versao[3].Value
if ($codigo -lt 1) { throw "versao invalida no Cargo.toml" }

try {
    if ($Release) {
        foreach ($v in 'CRM360_ANDROID_KEYSTORE', 'CRM360_ANDROID_KEYSTORE_SENHA') {
            if (-not [Environment]::GetEnvironmentVariable($v)) { throw "falta a variavel $v" }
        }
        $senha = $env:CRM360_ANDROID_KEYSTORE_SENHA
        # a senha vai entre aspas no TOML e no Gradle: so' letras e numeros, como a que o script da chave sorteia
        if ($senha -notmatch '^[A-Za-z0-9]+$') { throw "a senha da chave tem caractere fora de [A-Za-z0-9]" }
        New-Item -ItemType Directory -Force (Split-Path $jks) | Out-Null
        Copy-Item $env:CRM360_ANDROID_KEYSTORE $jks -Force
        $assinatura = "`n[bundle.android]`njks_file = `"$jksNome`"`njks_password = `"$senha`"`n" +
            "key_alias = `"gaiacrm360`"`nkey_password = `"$senha`"`n"
        [IO.File]::WriteAllText($toml, [Text.Encoding]::UTF8.GetString($original) + $assinatura)
    }
    $perfil = if ($Release) { 'release' } else { 'debug' }
    Push-Location $ui
    try {
        $args_dx = @('build', '--android', '--features', 'mobile', '--target', 'aarch64-linux-android')
        if ($Release) { $args_dx += '--release' }
        & dx @args_dx
        if ($LASTEXITCODE) { throw "dx build falhou ($LASTEXITCODE)" }
    } finally {
        Pop-Location
    }

    # o projeto Gradle que o `dx` gerou: troca o versionCode e empacota de novo (o Rust ja' esta' compilado)
    $projeto = Join-Path $raiz "target/dx/crm360-ui/$perfil/android/app"
    $gradle = Join-Path $projeto 'app/build.gradle.kts'
    $texto = [IO.File]::ReadAllText($gradle)
    if ($texto -notmatch 'versionCode = 1\b') { throw "o build.gradle.kts gerado nao tem 'versionCode = 1'" }
    [IO.File]::WriteAllText($gradle, ($texto -replace 'versionCode = 1\b', "versionCode = $codigo"))
    # a pasta do aplicativo tem o cookie da sessao e o servidor pareado: nao vai para a copia do Google nem para outro
    # aparelho (ate' o Android 11 quem manda e' `allowBackup`; do 12 em diante, tambem as regras)
    $manifesto = Join-Path $projeto 'app/src/main/AndroidManifest.xml'
    $texto = [IO.File]::ReadAllText($manifesto)
    if (([regex]::Matches($texto, '<application ')).Count -ne 1 -or $texto -match 'allowBackup') { throw "o AndroidManifest.xml gerado mudou de forma" }
    [IO.File]::WriteAllText($manifesto, $texto.Replace('<application ',
            '<application android:allowBackup="false" android:fullBackupContent="false" android:dataExtractionRules="@xml/sem_copia" '))
    $tudo = ('root', 'file', 'database', 'sharedpref', 'external' | ForEach-Object { "<exclude domain=`"$_`" path=`".`"/>" }) -join ''
    [IO.File]::WriteAllText((Join-Path $projeto 'app/src/main/res/xml/sem_copia.xml'),
        "<?xml version=`"1.0`" encoding=`"utf-8`"?><data-extraction-rules><cloud-backup>$tudo</cloud-backup><device-transfer>$tudo</device-transfer></data-extraction-rules>")
    $tarefa = if ($Release) { 'assembleRelease' } else { 'assembleDebug' }
    Push-Location $projeto
    try {
        $gradlew = if ($IsWindows) { '.\gradlew.bat' } else { './gradlew' }
        & $gradlew $tarefa --quiet
        if ($LASTEXITCODE) { throw "gradle $tarefa falhou ($LASTEXITCODE)" }
    } finally {
        Pop-Location
    }
    $apk = Join-Path $projeto "app/build/outputs/apk/$perfil/app-$perfil.apk"
    if (-not (Test-Path $apk)) { throw "APK nao saiu: $apk" }
    "APK $apk ($((Get-Item $apk).Length) bytes), versionCode $codigo"
} finally {
    [IO.File]::WriteAllBytes($toml, $original)
    if (Test-Path $jks) { Remove-Item $jks -Force }
    if ($Release) {
        # a senha tambem foi parar no Gradle gerado: sai de la' depois de usada
        $gradle = Join-Path $raiz 'target/dx/crm360-ui/release/android/app/app/build.gradle.kts'
        if (Test-Path $gradle) {
            $t = [IO.File]::ReadAllText($gradle) -replace '(storePassword|keyPassword) = "[^"]*"', '$1 = ""'
            [IO.File]::WriteAllText($gradle, $t)
        }
    }
}
