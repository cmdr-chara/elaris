@echo off
rem Runs the Elaris developer commands from Command Prompt or PowerShell on Windows.
setlocal
set "ELARIS_PYTHON_ARGS="
if defined ELARIS_PYTHON set "ELARIS_PYTHON=%ELARIS_PYTHON:"=%"
if not defined ELARIS_PYTHON (
    where py >nul 2>nul && (set "ELARIS_PYTHON=py" & set "ELARIS_PYTHON_ARGS=-3") || (set "ELARIS_PYTHON=python")
)
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if defined CARGO_HOME set "PATH=%CARGO_HOME%\bin;%PATH%"
"%ELARIS_PYTHON%" %ELARIS_PYTHON_ARGS% -c "import sys; sys.exit(sys.version_info < (3, 9))" 2>nul || (
    echo elaris: Python 3.9 or newer is required; set ELARIS_PYTHON to a compatible interpreter. 1>&2
    exit /b 1
)
"%ELARIS_PYTHON%" %ELARIS_PYTHON_ARGS% "%~dp0tools\cli.py" %*
