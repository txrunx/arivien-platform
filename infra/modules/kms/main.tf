# kms: One key for each tenant, new every year.
# SKELETON. No provider is chosen, so nothing can be created. `terraform plan` stops here on
# purpose, instead of reporting success for nothing. Design: docs/05-cloud-setup.md
variable "environment" { type = string }

resource "terraform_data" "not_built" {
  lifecycle {
    precondition {
      condition     = false
      error_message = "The module kms is a skeleton: see docs/05-cloud-setup.md, chapter 5.5."
    }
  }
}
