package main
import ("fmt";"net/http";"log")
func main(){http.HandleFunc("/",func(w http.ResponseWriter,r *http.Request){fmt.Fprintln(w,"CyanBox")});log.Fatal(http.ListenAndServe(":8080",nil))}
