rem Stands in for `agy`.
set "state=%~dp0agy.txt"
rem Not one log for all tools: they run at the same time, and while one appends to
rem a file, the others cannot.
>>"%~dp0agy-calls.log" echo agy %*
goto %~2

:list
if not exist "%state%" (
    echo No MCP servers configured.
    exit /b 0
)
echo NAME    TYPE   STATUS   COMMAND/URL
type "%state%"
exit /b 0

:add
rem mcp add floret -- <program> mcp
>"%state%" echo floret  stdio  enabled  %~5 %~6
exit /b 0

:remove
del "%state%"
exit /b 0
