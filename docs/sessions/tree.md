# The conversation tree

`/tree`, or `Esc` twice, shows everything that happened in the session, and lets you go back.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../images/tree-light.webp">
  <img src="../images/tree-dark.webp" alt="The conversation tree">
</picture>

## Going back

| You select | `Enter` does this |
|---|---|
| One of your messages | Goes back to before it and puts its text into the input line, so you can change it and send it again |
| An answer or a finished tool call | Goes back to right after it |

What came later is not deleted. It stays in the tree as another branch, and you can return to it the same way.

Files are not changed back.

## Finding a place

Type to search. `Tab` switches what is shown: `default`, `messages`, `user` or `all`. `←` and `→` fold and unfold a branch.
