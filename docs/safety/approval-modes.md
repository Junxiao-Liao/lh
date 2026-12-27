# Approval modes

The approval mode decides which actions run without asking you. `Shift+Tab` switches to the next one. The status line shows the current mode.

## manual

The model may read files in the project. Every edit and every command asks. Nothing is remembered. This is the default.

## allow_edits

Edits in the project run. A command or a connection asks if it is risky.

## auto

Edits and commands run. A connection asks if it is risky.

## more_auto

Edits run, and so do all commands in the [sandbox](sandbox.md). Everything else asks if it is risky. Without a sandbox this is the same as `auto`.

## yolo

Nothing asks. Use it only where a mistake does no harm, such as a throwaway machine.

## What risky means

Commands that only read are known to `lh` and run at once. For others, a model judges whether the action is risky: the `Reviewer` in `/config`, Models, or the model of the conversation if you did not choose one. If it cannot decide, you are asked.

## Always asked

Writing into the directories of `lh` itself, where your settings and keys are, asks in every mode, even in `yolo`.

## This project or all

`Shift+Tab` changes the mode of this project and saves it. `/config`, Approvals does the same, and after `Ctrl+S` sets the mode for all projects.
