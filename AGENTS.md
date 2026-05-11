1. It is extremely important to add comments, especially to explain why a
   certain piece of code is implemented in a certain way or why a certain design
   decision was made. This is crucial for future maintainers of the codebase, as
   it helps them understand the reasoning behind the implementation and makes it
   easier for them to make informed decisions when modifying the code in the
   future. You may even write entire paragraphs of comments if you think it is
   necessary to explain the code and the reasoning behind it. The more detailed
   and comprehensive the comments are, the better it is for future maintainers
   of the codebase.
2. Prefer cargo clippy over cargo check
3. Always be mindful of performance, especially in hot code paths.
4. When debugging a problem, it tends to be better to add logging around the
   affected areas to make sure you understand the problem, before attempting a
   fix.
