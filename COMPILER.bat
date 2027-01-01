@echo off
setlocal
title Argotherm - compilation
cd /d "%~dp0"
if exist "%USERPROFILE%\.cargo\bin" set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

where cargo >nul 2>&1
if errorlevel 1 (
    echo Rust est introuvable.
    echo Installez-le depuis https://rustup.rs puis relancez ce fichier.
    goto fail
)
where dotnet >nul 2>&1
if errorlevel 1 goto nodotnet
dotnet --list-sdks | findstr /b "10." >nul
if errorlevel 1 goto nodotnet

tasklist /NH /FI "IMAGENAME eq Argotherm.exe" 2>nul | find /i "Argotherm.exe" >nul
if not errorlevel 1 (
    echo Argotherm est ouvert. Quittez-le ^(clic droit sur son icone, Quitter^)
    echo puis appuyez sur une touche.
    pause >nul
)

echo Compilation en cours, la premiere fois peut prendre plusieurs minutes...
echo.
cargo run --release -p xtask -- dist
if errorlevel 1 (
    echo.
    echo La compilation a echoue. Envoyez le texte affiche ci-dessus.
    goto fail
)

echo.
echo Termine : l'installeur Installer.Argotherm.[version].exe est dans le dossier Distribution.
start "" explorer "%~dp0Distribution"
pause
exit /b 0

:nodotnet
echo Le SDK .NET 10 est introuvable.
echo Installez-le depuis https://dotnet.microsoft.com/download/dotnet/10.0

:fail
echo.
pause
exit /b 1
