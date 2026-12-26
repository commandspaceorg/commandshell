
using namespace System.Management.Automation
using namespace System.Management.Automation.Language

Register-ArgumentCompleter -Native -CommandName 'commandshell' -ScriptBlock {
    param($wordToComplete, $commandAst, $cursorPosition)

    $commandElements = $commandAst.CommandElements
    $command = @(
        'commandshell'
        for ($i = 1; $i -lt $commandElements.Count; $i++) {
            $element = $commandElements[$i]
            if ($element -isnot [StringConstantExpressionAst] -or
                $element.StringConstantType -ne [StringConstantType]::BareWord -or
                $element.Value.StartsWith('-') -or
                $element.Value -eq $wordToComplete) {
                break
        }
        $element.Value
    }) -join ';'

    $completions = @(switch ($command) {
        'commandshell' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('-V', '-V ', [CompletionResultType]::ParameterName, 'Print version')
            [CompletionResult]::new('--version', '--version', [CompletionResultType]::ParameterName, 'Print version')
            [CompletionResult]::new('build', 'build', [CompletionResultType]::ParameterValue, 'Scan views and apply the resulting configuration')
            [CompletionResult]::new('run', 'run', [CompletionResultType]::ParameterValue, 'Launch a view (select from actions)')
            [CompletionResult]::new('init', 'init', [CompletionResultType]::ParameterValue, 'Source this for shell initialization')
            [CompletionResult]::new('list', 'list', [CompletionResultType]::ParameterValue, 'Display the currently compiled configuration')
            [CompletionResult]::new('download', 'download', [CompletionResultType]::ParameterValue, 'Download a remote action by catalog ID')
            [CompletionResult]::new('registry', 'registry', [CompletionResultType]::ParameterValue, 'Browse or refresh the official action registry catalog')
            [CompletionResult]::new('remove', 'remove', [CompletionResultType]::ParameterValue, 'Remove an installed remote action')
            [CompletionResult]::new('update', 'update', [CompletionResultType]::ParameterValue, 'Update one or all installed remote actions')
            [CompletionResult]::new('publish', 'publish', [CompletionResultType]::ParameterValue, 'Check an action manifest for publishing')
            [CompletionResult]::new('doctor', 'doctor', [CompletionResultType]::ParameterValue, 'Check host compatibility and dependencies for installed remote actions')
            [CompletionResult]::new('config', 'config', [CompletionResultType]::ParameterValue, 'Inspect or dump the current configuration')
            break
        }
        'commandshell;build' {
            [CompletionResult]::new('-m', '-m', [CompletionResultType]::ParameterName, 'Additional path to scan for views (a view dir or directory tree); may be repeated')
            [CompletionResult]::new('--view', '--view', [CompletionResultType]::ParameterName, 'Additional path to scan for views (a view dir or directory tree); may be repeated')
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('--no-apply', '--no-apply', [CompletionResultType]::ParameterName, 'Scan and write the compiled cache without applying it')
            [CompletionResult]::new('--no-scan', '--no-scan', [CompletionResultType]::ParameterName, 'Apply the existing compiled cache without rescanning')
            [CompletionResult]::new('--dry', '--dry', [CompletionResultType]::ParameterName, 'Preview generated output without writing files')
            [CompletionResult]::new('--save-envs', '--save-envs', [CompletionResultType]::ParameterName, 'Persist resolved environment values into the cache')
            [CompletionResult]::new('--allow-overrides', '--allow-overrides', [CompletionResultType]::ParameterName, 'Allow duplicate action declarations (last one wins) instead of erroring')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;run' {
            [CompletionResult]::new('--tags', '--tags', [CompletionResultType]::ParameterName, 'Only show actions carrying a matching tag (replaces `[run] default_tags`)')
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('-r', '-r', [CompletionResultType]::ParameterName, 'r')
            [CompletionResult]::new('--rescan', '--rescan', [CompletionResultType]::ParameterName, 'rescan')
            [CompletionResult]::new('--print', '--print', [CompletionResultType]::ParameterName, 'Print the selected action instead of running it')
            [CompletionResult]::new('--all', '--all', [CompletionResultType]::ParameterName, 'Include hidden/private views and actions')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;init' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;list' {
            [CompletionResult]::new('--tags', '--tags', [CompletionResultType]::ParameterName, 'Only list actions carrying a matching tag')
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('--local', '--local', [CompletionResultType]::ParameterName, 'local')
            [CompletionResult]::new('--remote', '--remote', [CompletionResultType]::ParameterName, 'remote')
            [CompletionResult]::new('--json', '--json', [CompletionResultType]::ParameterName, 'Print the installed views as JSON')
            [CompletionResult]::new('--all', '--all', [CompletionResultType]::ParameterName, 'Include hidden/private views and actions')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;download' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('--json', '--json', [CompletionResultType]::ParameterName, 'Print the action check report as JSON without installing')
            [CompletionResult]::new('-y', '-y', [CompletionResultType]::ParameterName, 'Install without prompting (warns on unmet conditions or missing dependencies)')
            [CompletionResult]::new('--yes', '--yes', [CompletionResultType]::ParameterName, 'Install without prompting (warns on unmet conditions or missing dependencies)')
            [CompletionResult]::new('--refresh', '--refresh', [CompletionResultType]::ParameterName, 'Bypass the local registry cache when resolving a catalog ID')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;registry' {
            [CompletionResult]::new('--tags', '--tags', [CompletionResultType]::ParameterName, 'Only list catalog actions carrying a matching tag')
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('--refresh', '--refresh', [CompletionResultType]::ParameterName, 'Bypass ETag cache and re-fetch `index.json`')
            [CompletionResult]::new('--all', '--all', [CompletionResultType]::ParameterName, 'Include actions whose host conditions do not match this machine')
            [CompletionResult]::new('--json', '--json', [CompletionResultType]::ParameterName, 'Print the catalog index as JSON')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;remove' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('--prune', '--prune', [CompletionResultType]::ParameterName, 'Remove dangling `[[include]] view = "remote"` references from local view configs')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;update' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('-y', '-y', [CompletionResultType]::ParameterName, 'Apply updates without prompting')
            [CompletionResult]::new('--yes', '--yes', [CompletionResultType]::ParameterName, 'Apply updates without prompting')
            [CompletionResult]::new('--refresh', '--refresh', [CompletionResultType]::ParameterName, 'Bypass ETag cache when fetching the catalog')
            [CompletionResult]::new('--prune', '--prune', [CompletionResultType]::ParameterName, 'Remove dangling `[[include]] view = "remote"` references to missing actions from local view configs')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;publish' {
            [CompletionResult]::new('--against', '--against', [CompletionResultType]::ParameterName, 'Baseline `action.toml`, action folder, actions root, or `index.json` to check against; may be repeated')
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('--pr', '--pr', [CompletionResultType]::ParameterName, 'Open a pull request against commandspaceorg/actions after validation')
            [CompletionResult]::new('--refresh', '--refresh', [CompletionResultType]::ParameterName, 'Bypass ETag cache and fetch the live registry index for version comparison')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;doctor' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('--json', '--json', [CompletionResultType]::ParameterName, 'Print the diagnostic report as JSON')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;config' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('paths', 'paths', [CompletionResultType]::ParameterValue, 'Show resolved configuration paths')
            [CompletionResult]::new('dump', 'dump', [CompletionResultType]::ParameterValue, 'Write missing default config files (TTY) or print resolved config.toml (piped)')
            break
        }
        'commandshell;config;paths' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('--json', '--json', [CompletionResultType]::ParameterName, 'Print the resolved configuration paths and defaults as JSON')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'commandshell;config;dump' {
            [CompletionResult]::new('--shell', '--shell', [CompletionResultType]::ParameterName, 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'v')
            [CompletionResult]::new('-q', '-q', [CompletionResultType]::ParameterName, 'q')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
    })

    $completions.Where{ $_.CompletionText -like "$wordToComplete*" } |
        Sort-Object -Property ListItemText
}
