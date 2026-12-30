# Tab completion for plugover. Each Tab asks plugover itself. What is typed is handed over as
# plain text, so nothing in it runs before Enter does.
Register-ArgumentCompleter -Native -CommandName plugover, plugover.exe -ScriptBlock {
    param($word, $command, $cursor)
    $typed = @($command.CommandElements | Where-Object { $_.Extent.StartOffset -lt $cursor } | ForEach-Object {
        if ($_ -is [System.Management.Automation.Language.StringConstantExpressionAst]) { $_.Value } else { $_.Extent.Text }
    } | ForEach-Object { $_.Replace('"', '') })
    # Windows PowerShell drops empty words; two quotes stand for one the old way, on any version.
    $PSNativeCommandArgumentPassing = 'Legacy'
    if (-not $word) { $typed += '""' }
    $before = $env:COMPLETE
    $encoding = [Console]::OutputEncoding
    try {
        $env:COMPLETE = 'powershell'
        [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
        $found = @(& plugover -- $typed)
    } finally {
        $env:COMPLETE = $before
        [Console]::OutputEncoding = $encoding
    }
    foreach ($line in $found) {
        $name, $help = $line -split "`t", 2
        if (-not $name) { continue }
        if (-not $help) { $help = $name }
        $text = if ($name -match '[^\w:./=+\-]') { "'" + $name.Replace("'", "''") + "'" } else { $name }
        [System.Management.Automation.CompletionResult]::new($text, $name, 'ParameterValue', $help)
    }
}
