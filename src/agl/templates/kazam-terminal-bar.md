<!--spec-->
Compare a small set of categories from the workflow's actual results. Give
the chart a title with the unit, put one category per line, and print the
exact value after each bar. Keep it readable at 40 columns and show zero
without a bar. Use one scale across all rows.

Copy the format below using the real labels and values; the sample data is
illustrative. If the agent already has Kazam and shell access, it can instead
render a bar chart from real-data YAML with
`kazam viz results.yaml --format terminal --width 40 --ascii`. Use
`kazam viz --example bar` for the YAML shape, not for the data. If the
command is unavailable or fails, write the text chart directly. Do not
install Kazam or stop the workflow just to produce this output.

<!--samples-->
```text
Resolved this week (tickets)
Billing  ######  12
Access   ####     8
Setup    ##       4
Other             0
```
