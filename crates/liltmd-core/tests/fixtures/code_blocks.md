# Code Blocks

Backtick fence with language:

```rust
fn main() {
    println!("hello");
}
```

Tilde fence with language:

~~~python
def greet(name):
    return f"hi {name}"
~~~

Fence with more backticks containing triple backticks:

````markdown
# Inner title
```rust
let a = 1;
```
````

A fence without language:

```
plain text line
second line
```

Empty fenced block:

```js
```

Indented code block:

    fn indented() {
        let x = 42;
    }

Back to a paragraph.

~~~json
{"key": [1, 2, 3]}
~~~

Unclosed fence at end of file:

```bash
echo "unclosed"
echo "still code"
