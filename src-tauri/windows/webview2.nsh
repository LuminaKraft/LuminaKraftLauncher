!include "LogicLib.nsh"
!include "x64.nsh"

LangString LK_WebViewPrompt 1033 "LuminaKraft requires Microsoft Edge WebView2 Runtime. Install the Microsoft prerequisite now?"
LangString LK_WebViewPrompt 1034 "LuminaKraft requiere Microsoft Edge WebView2 Runtime. ¿Instalar ahora el requisito de Microsoft?"
LangString LK_WebViewFailed 1033 "WebView2 could not be verified or installed. Install WebView2 Evergreen Runtime from Microsoft and run this installer again."
LangString LK_WebViewFailed 1034 "No se pudo verificar o instalar WebView2. Instala WebView2 Evergreen Runtime desde Microsoft y vuelve a ejecutar este instalador."

!define LK_WEBVIEW_KEY "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define LK_WEBVIEW_INPUT "${__FILEDIR__}\WebView2Bootstrapper.exe"

!macro NSIS_HOOK_PREINSTALL
  Push $0
  Push $1
  Push $2
  ReadRegStr $0 HKLM "${LK_WEBVIEW_KEY}" "pv"
  ${If} ${RunningX64}
    ReadRegStr $1 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${Else}
    StrCpy $1 ""
  ${EndIf}
  ReadRegStr $2 HKCU "${LK_WEBVIEW_KEY}" "pv"

  ${If} $0 == "0.0.0.0"
    StrCpy $0 ""
  ${EndIf}
  ${If} $1 == "0.0.0.0"
    StrCpy $1 ""
  ${EndIf}
  ${If} $2 == "0.0.0.0"
    StrCpy $2 ""
  ${EndIf}
  ${If} $0 == ""
  ${AndIf} $1 == ""
  ${AndIf} $2 == ""
    MessageBox MB_YESNO|MB_ICONQUESTION "$(LK_WebViewPrompt)" /SD IDYES IDYES lk_webview_install
    SetErrorLevel 1
    Abort
    lk_webview_install:
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    File "${LK_WEBVIEW_INPUT}"
    System::Call 'kernel32::SetEnvironmentVariableW(w "LK_WEBVIEW_BOOTSTRAPPER", w "$PLUGINSDIR\WebView2Bootstrapper.exe") i.r1'
    ${If} $1 == 0
      SetErrorLevel 1
      Abort "$(LK_WebViewFailed)"
    ${EndIf}
    ; Hold a sharing lock across verification and execution of the Microsoft-signed PE.
    StrCpy $0 "failed"
    ClearErrors
    ExecWait `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -Command "$$ErrorActionPreference='Stop';$$p=$$env:LK_WEBVIEW_BOOTSTRAPPER;$$f=[IO.File]::Open($$p,'Open','Read','Read');try{$$s=Get-AuthenticodeSignature -LiteralPath $$p;if($$s.Status -ne 'Valid' -or $$s.SignatureType -ne 'Authenticode' -or $$s.SignerCertificate.GetNameInfo('SimpleName',$$false) -ne 'Microsoft Corporation' -or $$s.SignerCertificate.Issuer -notmatch '^CN=Microsoft Code Signing PCA'){exit 1};exit (Start-Process -FilePath $$p -ArgumentList '/silent','/install' -Wait -PassThru).ExitCode}finally{$$f.Dispose()}"` $0
    ${If} ${Errors}
      StrCpy $0 "failed"
    ${EndIf}
    System::Call 'kernel32::SetEnvironmentVariableW(w "LK_WEBVIEW_BOOTSTRAPPER", p 0) i'
    SetOutPath "$INSTDIR"
    ${If} $0 != 0
      SetErrorLevel 1
      Abort "$(LK_WebViewFailed)"
    ${EndIf}
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
!macroend
