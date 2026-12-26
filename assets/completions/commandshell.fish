# Print an optspec for argparse to handle cmd's options that are independent of any subcommand.
function __fish_commandshell_global_optspecs
    string join \n v q shell= h/help V/version
end

function __fish_commandshell_needs_command
    # Figure out if the current invocation already has a command.
    set -l cmd (commandline -opc)
    set -e cmd[1]
    argparse -s (__fish_commandshell_global_optspecs) -- $cmd 2>/dev/null
    or return
    if set -q argv[1]
        # Also print the command, so this can be used to figure out what it is.
        echo $argv[1]
        return 1
    end
    return 0
end

function __fish_commandshell_using_subcommand
    set -l cmd (__fish_commandshell_needs_command)
    test -z "$cmd"
    and return 1
    contains -- $cmd[1] $argv
end

complete -c commandshell -n "__fish_commandshell_needs_command" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_needs_command" -s v
complete -c commandshell -n "__fish_commandshell_needs_command" -s q
complete -c commandshell -n "__fish_commandshell_needs_command" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_needs_command" -s V -l version -d 'Print version'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "build" -d 'Scan views and apply the resulting configuration'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "run" -d 'Launch a view (select from actions)'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "init" -d 'Source this for shell initialization'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "list" -d 'Display the currently compiled configuration'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "download" -d 'Download a remote action by catalog ID'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "registry" -d 'Browse or refresh the official action registry catalog'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "remove" -d 'Remove an installed remote action'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "update" -d 'Update one or all installed remote actions'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "publish" -d 'Check an action manifest for publishing'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "doctor" -d 'Check host compatibility and dependencies for installed remote actions'
complete -c commandshell -n "__fish_commandshell_needs_command" -f -a "config" -d 'Inspect or dump the current configuration'
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -s m -l view -d 'Additional path to scan for views (a view dir or directory tree); may be repeated' -r -F
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -l no-apply -d 'Scan and write the compiled cache without applying it'
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -l no-scan -d 'Apply the existing compiled cache without rescanning'
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -l dry -d 'Preview generated output without writing files'
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -l save-envs -d 'Persist resolved environment values into the cache'
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -l allow-overrides -d 'Allow duplicate action declarations (last one wins) instead of erroring'
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand build" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand run" -l tags -d 'Only show actions carrying a matching tag (replaces `[run] default_tags`)' -r
complete -c commandshell -n "__fish_commandshell_using_subcommand run" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand run" -s r -l rescan
complete -c commandshell -n "__fish_commandshell_using_subcommand run" -l print -d 'Print the selected action instead of running it'
complete -c commandshell -n "__fish_commandshell_using_subcommand run" -l all -d 'Include hidden/private views and actions'
complete -c commandshell -n "__fish_commandshell_using_subcommand run" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand run" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand run" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand init" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand init" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand init" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand init" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -l tags -d 'Only list actions carrying a matching tag' -r
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -l local
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -l remote
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -l json -d 'Print the installed views as JSON'
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -l all -d 'Include hidden/private views and actions'
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand list" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand download" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand download" -l json -d 'Print the action check report as JSON without installing'
complete -c commandshell -n "__fish_commandshell_using_subcommand download" -s y -l yes -d 'Install without prompting (warns on unmet conditions or missing dependencies)'
complete -c commandshell -n "__fish_commandshell_using_subcommand download" -l refresh -d 'Bypass the local registry cache when resolving a catalog ID'
complete -c commandshell -n "__fish_commandshell_using_subcommand download" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand download" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand download" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand registry" -l tags -d 'Only list catalog actions carrying a matching tag' -r
complete -c commandshell -n "__fish_commandshell_using_subcommand registry" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand registry" -l refresh -d 'Bypass ETag cache and re-fetch `index.json`'
complete -c commandshell -n "__fish_commandshell_using_subcommand registry" -l all -d 'Include actions whose host conditions do not match this machine'
complete -c commandshell -n "__fish_commandshell_using_subcommand registry" -l json -d 'Print the catalog index as JSON'
complete -c commandshell -n "__fish_commandshell_using_subcommand registry" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand registry" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand registry" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand remove" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand remove" -l prune -d 'Remove dangling `[[include]] view = "remote"` references from local view configs'
complete -c commandshell -n "__fish_commandshell_using_subcommand remove" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand remove" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand remove" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand update" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand update" -s y -l yes -d 'Apply updates without prompting'
complete -c commandshell -n "__fish_commandshell_using_subcommand update" -l refresh -d 'Bypass ETag cache when fetching the catalog'
complete -c commandshell -n "__fish_commandshell_using_subcommand update" -l prune -d 'Remove dangling `[[include]] view = "remote"` references to missing actions from local view configs'
complete -c commandshell -n "__fish_commandshell_using_subcommand update" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand update" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand update" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand publish" -l against -d 'Baseline `action.toml`, action folder, actions root, or `index.json` to check against; may be repeated' -r -F
complete -c commandshell -n "__fish_commandshell_using_subcommand publish" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand publish" -l pr -d 'Open a pull request against commandspaceorg/actions after validation'
complete -c commandshell -n "__fish_commandshell_using_subcommand publish" -l refresh -d 'Bypass ETag cache and fetch the live registry index for version comparison'
complete -c commandshell -n "__fish_commandshell_using_subcommand publish" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand publish" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand publish" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand doctor" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand doctor" -l json -d 'Print the diagnostic report as JSON'
complete -c commandshell -n "__fish_commandshell_using_subcommand doctor" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand doctor" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand doctor" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and not __fish_seen_subcommand_from paths dump" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and not __fish_seen_subcommand_from paths dump" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and not __fish_seen_subcommand_from paths dump" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and not __fish_seen_subcommand_from paths dump" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and not __fish_seen_subcommand_from paths dump" -f -a "paths" -d 'Show resolved configuration paths'
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and not __fish_seen_subcommand_from paths dump" -f -a "dump" -d 'Write missing default config files (TTY) or print resolved config.toml (piped)'
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from paths" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from paths" -l json -d 'Print the resolved configuration paths and defaults as JSON'
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from paths" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from paths" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from paths" -s h -l help -d 'Print help'
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from dump" -l shell -d 'Shell to generate artifacts for and run actions in (defaults to `default_shell`, then `$SHELL`)' -r -f -a "zsh\t''
bash\t''
fish\t''
posix\t''"
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from dump" -s v
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from dump" -s q
complete -c commandshell -n "__fish_commandshell_using_subcommand config; and __fish_seen_subcommand_from dump" -s h -l help -d 'Print help'
